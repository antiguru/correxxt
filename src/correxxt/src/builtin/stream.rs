//! The stream builtins. Each resolves its first argument to a `Stream` through
//! the running activation's table and sends the message named after itself
//! with the arguments that followed, positionally, so an omitted middle
//! argument arrives omitted.

use correxxt_core::{Decoded, ObjRef};
use correxxt_num::{DIGITS64, Number};

use super::{Args, arg, optional_string, required_string};
use crate::error::Raised;
use crate::{Failure, Interp};

/// The letters `LINES`'s option may begin with.
pub(crate) const LINES_OPTIONS: &str = "CN";

/// The letters `STREAM`'s operation may begin with.
pub(crate) const STREAM_OPTIONS: &str = "SDC";

/// The stream `args`' first argument names, as [`Interp::resolve_stream`]
/// answers it.
fn named_stream(
    interp: &mut Interp,
    args: Args<'_>,
    input: bool,
    added: bool,
) -> Result<Option<ObjRef>, Failure> {
    let Some(value) = arg(args, 1) else {
        return interp.resolve_stream(b"", input, added);
    };
    if let Some(stream) = interp.remembered_stream(value) {
        return Ok(Some(stream));
    }
    let name = interp.to_text(value).into_owned();
    interp.resolve_stream(&name, input, added)
}

/// Resolves `args`' first argument and sends `message` the rest of them.
/// `added` says whether a miss may leave the stream in the table.
fn send_to_stream(
    interp: &mut Interp,
    args: Args<'_>,
    message: &[u8],
    input: bool,
    added: bool,
) -> Result<ObjRef, Failure> {
    let Some(stream) = named_stream(interp, args, input, added)? else {
        return Ok(missing_standard_stream(interp, args, message));
    };
    interp.roots.activity_mut().push_temp(stream);
    // **Guarded**: `values_from` slices from its argument, so asking for the
    // tail of a call that wrote no positions at all panics rather than
    // answering an empty slice, and an omitted name is a call with none.
    let rest: Vec<Option<ObjRef>> = if args.len() < 2 {
        Vec::new()
    } else {
        args.values_from(2).to_vec()
    };
    let caller = interp.caller();
    pinned!(
        interp,
        crate::pinning::PinKind::StreamWrapper,
        interp.send_message(stream, message, None, &rest, caller)
    )?
    .ok_or_else(|| {
        interp.activity.builtin_answered_nothing = true;
        Failure::from(Raised::no_data_returned(message))
    })
}

/// What `message` answers for a standard stream whose entry `.local` does not
/// hold (r[env.objects.missing]): a read finds nothing, and a write goes
/// to the standard output, or to the standard error for `STDERR`, as `SAY`
/// does without its entry.
fn missing_standard_stream(interp: &mut Interp, args: Args<'_>, message: &[u8]) -> ObjRef {
    let line = match message {
        b"LINEOUT" => true,
        b"CHAROUT" => false,
        b"CHARS" => return interp.counted(0),
        _ => return interp.text(b""),
    };
    if let Some(value) = arg(args, 2) {
        let mut bytes = interp.to_text(value).into_owned();
        if line {
            bytes.extend_from_slice(crate::version::LINE_END);
        }
        let error = arg(args, 1).is_some_and(|name| {
            let name = interp.to_text(name);
            let bare = name.strip_suffix(b":").unwrap_or(&name);
            bare.eq_ignore_ascii_case(b"STDERR")
        });
        if error {
            interp.write_err(&bytes);
        } else {
            interp.write_out(&bytes);
        }
    }
    interp.counted(0)
}

/// The arguments at `positions`, which may be omitted: each present
/// one must be a whole number in the `int64_t` range, or it is 40.12.
fn whole_positions(
    interp: &mut Interp,
    name: &[u8],
    args: Args<'_>,
    positions: &[usize],
) -> Result<(), Failure> {
    for &position in positions {
        let Some(value) = arg(args, position) else {
            continue;
        };
        let whole = match value.decode() {
            Decoded::SmallInt(_) => true,
            _ => {
                let text = interp.to_text(value);
                Number::parse_bytes(&text)
                    .and_then(|number| number.int64_value(DIGITS64))
                    .is_some()
            }
        };
        if !whole {
            let named = args.object(position).unwrap_or(value);
            let found = interp.error_name_text(named)?;
            return Err(Raised::argument_not_whole(name, position, &found).into());
        }
    }
    Ok(())
}

/// The range a stream function's position or count must lie in, once
/// [`whole_positions`] has found it whole.
#[derive(Clone, Copy)]
enum Range {
    /// A position: 40.14 for 0 or less.
    Positive,
    /// CHARIN's count: 40.13 for less than 0.
    NonNegative,
    /// LINEIN's count: 40.904 for anything but 0 and 1.
    ZeroOrOne,
}

/// The ranges of a stream function's positions and counts, checked before
/// the stream is looked at, so that a stream that cannot be opened does not
/// hide them (`r[bif.index.stream.args]`).
fn ranged(
    interp: &mut Interp,
    name: &[u8],
    args: Args<'_>,
    checks: &[(usize, Range)],
) -> Result<(), Failure> {
    for &(position, range) in checks {
        let Some(value) = arg(args, position) else {
            continue;
        };
        let text = interp.to_text(value).into_owned();
        let number = match value.decode() {
            Decoded::SmallInt(number) => Some(number),
            _ => Number::parse_bytes(&text).and_then(|number| number.int64_value(DIGITS64)),
        };
        let Some(number) = number else {
            continue;
        };
        let raised = match range {
            Range::Positive if number <= 0 => Raised::argument_not_positive(name, position, &text),
            Range::NonNegative if number < 0 => {
                Raised::argument_not_non_negative_call(name, position, &text)
            }
            Range::ZeroOrOne if number != 0 && number != 1 => {
                Raised::argument_not_in_list(name, position, "0, 1", &text)
            }
            _ => continue,
        };
        return Err(raised.into());
    }
    Ok(())
}

/// `LINEIN(name, [line], [count])`.
pub(crate) fn linein(
    interp: &mut Interp,
    name: &'static [u8],
    args: Args<'_>,
) -> Result<ObjRef, Failure> {
    whole_positions(interp, name, args, &[2, 3])?;
    ranged(
        interp,
        name,
        args,
        &[(2, Range::Positive), (3, Range::ZeroOrOne)],
    )?;
    if names_queue(interp, args) {
        // The queue exit's first pass (`BUILTIN(LINEIN)`).
        if interp.exits.is_some()
            && let Some(line) = interp.pull_exit()?
        {
            return Ok(match line {
                Some(line) => interp.text(&line),
                None => ObjRef::NIL,
            });
        }
        return send_to_queue(interp, b"LINEIN", None);
    }
    send_to_stream(interp, args, b"LINEIN", true, true)
}

/// Whether the first argument is `QUEUE:`, in any case.
fn names_queue(interp: &mut Interp, args: Args<'_>) -> bool {
    arg(args, 1).is_some_and(|value| interp.to_text(value).eq_ignore_ascii_case(b"QUEUE:"))
}

/// `message` sent to `.local`'s `STDQUE`, with `argument`.
fn send_to_queue(
    interp: &mut Interp,
    message: &[u8],
    argument: Option<ObjRef>,
) -> Result<ObjRef, Failure> {
    // Without the entry the queue is empty and takes nothing
    // (r[env.objects.missing]).
    let Some(queue) = interp.local_route(b"STDQUE")? else {
        return Ok(match message {
            b"LINEIN" => interp.text(b""),
            _ => interp.counted(0),
        });
    };
    let caller = interp.caller();
    let arguments: &[Option<ObjRef>] = match argument {
        Some(_) => &[argument],
        None => &[],
    };
    let answer = pinned!(
        interp,
        crate::pinning::PinKind::PullWrapper,
        interp.send_message(queue, message, None, arguments, caller)
    )?;
    Ok(answer.unwrap_or(ObjRef::NIL))
}

/// `CHARIN(name, [start], [length])`.
pub(crate) fn charin(
    interp: &mut Interp,
    name: &'static [u8],
    args: Args<'_>,
) -> Result<ObjRef, Failure> {
    whole_positions(interp, name, args, &[2, 3])?;
    ranged(
        interp,
        name,
        args,
        &[(2, Range::Positive), (3, Range::NonNegative)],
    )?;
    if names_queue(interp, args) {
        return Err(Raised::syntax(40, 915, vec![name.to_vec()]).into());
    }
    send_to_stream(interp, args, b"CHARIN", true, true)
}

/// `CHAROUT(name, [string], [start])`.
pub(crate) fn charout(
    interp: &mut Interp,
    name: &'static [u8],
    args: Args<'_>,
) -> Result<ObjRef, Failure> {
    whole_positions(interp, name, args, &[3])?;
    ranged(interp, name, args, &[(3, Range::Positive)])?;
    if names_queue(interp, args) {
        return Err(Raised::syntax(40, 915, vec![name.to_vec()]).into());
    }
    send_to_stream(interp, args, b"CHAROUT", false, true)
}

/// `CHARS(name)`.
pub(crate) fn chars(
    interp: &mut Interp,
    name: &'static [u8],
    args: Args<'_>,
) -> Result<ObjRef, Failure> {
    if names_queue(interp, args) {
        return Err(Raised::syntax(40, 915, vec![name.to_vec()]).into());
    }
    send_to_stream(interp, args, b"CHARS", true, true)
}

/// `LINEOUT(name, [string], [line])`. **With neither a string nor a line the
/// entry is dropped after the send**, which is what closes the stream and
/// what makes the next `LINEOUT` to that name reopen it.
pub(crate) fn lineout(
    interp: &mut Interp,
    name: &'static [u8],
    args: Args<'_>,
) -> Result<ObjRef, Failure> {
    whole_positions(interp, name, args, &[3])?;
    ranged(interp, name, args, &[(3, Range::Positive)])?;
    if names_queue(interp, args) {
        return match arg(args, 2) {
            Some(line) => {
                // The queue exit's first pass (`BUILTIN(LINEOUT)`).
                if interp.exits.is_some() {
                    let text = interp.to_text(line).into_owned();
                    if interp.push_exit(&text, false)? {
                        return Ok(interp.counted(0));
                    }
                }
                send_to_queue(interp, b"QUEUE", Some(line))
            }
            None => Ok(interp.counted(0)),
        };
    }
    let answer = send_to_stream(interp, args, b"LINEOUT", false, true)?;
    if args.len() < 2 {
        let name = match arg(args, 1) {
            Some(value) => interp.to_text(value).into_owned(),
            None => Vec::new(),
        };
        interp.forget_stream(&name);
    }
    Ok(answer)
}

/// `LINES(name, [option])`. **The builtin's default is `NORMAL` where the
/// method's is `COUNT`**, and the builtin squashes a count to 1 or 0 itself
/// (`:2348-2391`), so `lines(f)` answers whether a line is there rather than
/// how many are left.
pub(crate) fn lines(
    interp: &mut Interp,
    name: &'static [u8],
    args: Args<'_>,
) -> Result<ObjRef, Failure> {
    let option = match arg(args, 2) {
        None => b'N',
        Some(value) => match interp.to_text(value).first().copied() {
            Some(byte) if byte.eq_ignore_ascii_case(&b'C') => b'C',
            Some(byte) if byte.eq_ignore_ascii_case(&b'N') => b'N',
            _ => {
                let shown = required_string(interp, args, 2);
                return Err(Raised::argument_not_in_list(name, 2, LINES_OPTIONS, &shown).into());
            }
        },
    };
    if names_queue(interp, args) {
        let answer = send_to_queue(interp, b"QUEUED", None)?;
        if option == b'C' {
            return Ok(answer);
        }
        let present = !answer_is_zero(interp, answer)?;
        return Ok(interp.text(if present { b"1" } else { b"0" }));
    }
    let Some(stream) = named_stream(interp, args, true, true)? else {
        return Ok(interp.counted(0));
    };
    interp.roots.activity_mut().push_temp(stream);
    // The option goes out as written, and `NORMAL` where it was omitted.
    let argument = match arg(args, 2) {
        Some(value) => value,
        None => interp.text(b"NORMAL"),
    };
    interp.roots.activity_mut().push_temp(argument);
    let caller = interp.caller();
    let answer = pinned!(
        interp,
        crate::pinning::PinKind::StreamWrapper,
        interp.send_message(stream, b"LINES", None, &[Some(argument)], caller)
    )?
    .ok_or_else(|| Failure::from(Raised::no_result(b"LINES")))?;
    if option == b'C' {
        return Ok(answer);
    }
    // The quick answer is the builtin's own, not the destination's: measured,
    // a destination answering `7` gives `lines()` 1 and `lines(,'C')` 7.
    let present = !answer_is_zero(interp, answer)?;
    Ok(interp.text(if present { b"1" } else { b"0" }))
}

/// Whether the string representation of `answer` (what its `STRING` answers)
/// is a number equal to zero.
fn answer_is_zero(interp: &mut Interp, answer: ObjRef) -> Result<bool, Failure> {
    let text = interp.string_representation(answer)?;
    Ok(Number::parse_bytes(&text).is_some_and(|number| number.is_zero()))
}

/// `STREAM(name, [operation], [command])`. The operation is read by its first
/// letter only: `S` (the default) sends `STATE`, `D` sends `DESCRIPTION`, and
/// `C` sends `COMMAND` with the third argument. **The arity depends on the
/// operation** -- `S` and `D` refuse a third argument and `C` requires one --
/// so those two checks live here rather than in the row's flat min and max.
pub(crate) fn stream(
    interp: &mut Interp,
    name: &'static [u8],
    args: Args<'_>,
) -> Result<ObjRef, Failure> {
    let stream_name = required_string(interp, args, 1);
    // Measured: only the empty string is refused. A blank is a name and
    // answers UNKNOWN, and every other reader takes an empty name as the
    // default input or output rather than an error.
    if stream_name.is_empty() {
        return Err(Raised::invalid_stream_name(&stream_name).into());
    }
    let option = optional_string(interp, args, 2);
    let letter = match option.as_deref() {
        None => b'S',
        Some(text) => match text.first().copied() {
            Some(byte) if byte.eq_ignore_ascii_case(&b'S') => b'S',
            Some(byte) if byte.eq_ignore_ascii_case(&b'D') => b'D',
            Some(byte) if byte.eq_ignore_ascii_case(&b'C') => b'C',
            _ => return Err(Raised::argument_not_in_list(name, 2, STREAM_OPTIONS, text).into()),
        },
    };
    if letter == b'C' {
        if args.len() < 3 {
            return Err(Raised::not_enough_arguments(name, 3).into());
        }
    } else if args.len() > 2 {
        return Err(Raised::too_many_arguments(name, 2).into());
    }
    let command = if letter == b'C' {
        Some(required_string(interp, args, 3))
    } else {
        None
    };
    // `&added`: STATE and DESCRIPTION never populate the table, and neither
    // does a command that is not an OPEN, CLOSE or SEEK -- which is why
    // `stream(n,'S')` on an unknown name leaves nothing behind.
    let touches = command.as_deref().and_then(first_command).is_some();
    // The direction is unreachable here and measured so: `stream('')` and
    // `stream('','S')` are both 40.27 above, so the empty name never gets
    // this far and no default stream is ever chosen for `STREAM`.
    // A standard stream that `.local` does not hold is asked through a new
    // `Stream` of that name, which no table keeps (r[env.objects.missing]).
    let stream = match named_stream(interp, args, true, touches)? {
        Some(stream) => stream,
        None => interp.new_stream_object(&stream_name)?,
    };
    interp.roots.activity_mut().push_temp(stream);
    let caller = interp.caller();
    let answer = match letter {
        b'S' => pinned!(
            interp,
            crate::pinning::PinKind::StreamWrapper,
            interp.send_message(stream, b"STATE", None, &[], caller)
        )?,
        b'D' => pinned!(
            interp,
            crate::pinning::PinKind::StreamWrapper,
            interp.send_message(stream, b"DESCRIPTION", None, &[], caller)
        )?,
        _ => {
            let text = command.clone().unwrap_or_default();
            let argument = interp.text_built(text);
            interp.roots.activity_mut().push_temp(argument);
            pinned!(
                interp,
                crate::pinning::PinKind::StreamWrapper,
                interp.send_message(stream, b"COMMAND", None, &[Some(argument)], caller)
            )?
        }
    };
    let answer = answer.ok_or_else(|| Failure::from(Raised::no_result(b"COMMAND")))?;
    // A CLOSE drops the entry, and an OPEN drops it when the answer is not
    // `READY:`; the command is the one its first word names
    // (r[bif.stream.command]).
    match command.as_deref().and_then(first_command) {
        Some(StreamCommand::Close) => interp.forget_stream(&stream_name),
        Some(StreamCommand::Open) if interp.to_text(answer).as_ref() != b"READY:" => {
            interp.forget_stream(&stream_name);
        }
        _ => {}
    }
    Ok(answer)
}

/// The commands the stream table follows.
#[derive(Clone, Copy, PartialEq, Eq)]
enum StreamCommand {
    Open,
    Close,
    Seek,
}

/// The command a `STREAM` command string names: its first word, in any case,
/// shortened to any of its leading letters (r[bif.stream.command]). Words
/// later in the string never count, so `query position close` is a `QUERY`
/// (r[bif.stream.command]). POSITION is a second name for SEEK (r[bif.stream.seek]).
fn first_command(command: &[u8]) -> Option<StreamCommand> {
    let word = command
        .split(|byte| matches!(byte, b' ' | b'\t'))
        .find(|word| !word.is_empty())?;
    let upper = word.to_ascii_uppercase();
    [
        (&b"OPEN"[..], StreamCommand::Open),
        (&b"CLOSE"[..], StreamCommand::Close),
        (&b"SEEK"[..], StreamCommand::Seek),
        (&b"POSITION"[..], StreamCommand::Seek),
    ]
    .into_iter()
    .find(|(name, _)| name.starts_with(&upper))
    .map(|(_, kind)| kind)
}
