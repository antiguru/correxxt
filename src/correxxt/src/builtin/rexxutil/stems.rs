//! The `REXXUTIL` routines over stem arrays and the caller's variables.

use std::ops::Range;

use correxxt_cast::CastFrom;
use correxxt_core::{Body, Decoded, ObjRef};
use correxxt_num::{DIGITS64, Number};

use super::{
    answer, c_string, check_arity, marshalled, optional_text, os_path, request_string_answer,
    required,
};
use crate::error::Raised;
use crate::{Failure, Interp};

/// The largest whole number an argument may be.
pub(crate) const MAX_WHOLENUMBER: i64 = 999_999_999_999_999_999;

/// An argument that names a stem (`util.index.stemname`): a stem itself, or a string naming a stem
/// variable of the caller's. The stem is held until the call ends.
pub(super) fn stem_argument(
    interp: &mut Interp,
    args: &[Option<ObjRef>],
    position: usize,
) -> Result<ObjRef, Failure> {
    let value = required(args, position)?;
    if interp.is_stem_object(value) {
        return Ok(value);
    }
    let text = interp.required_string_value(value)?;
    let name = interp.to_text(text).into_owned();
    if let Some(stem) = interp.context_stem_named(&name) {
        interp.roots.activity_mut().push_temp(stem);
        return Ok(stem);
    }
    let found = interp.error_name_text(value)?;
    Err(marshalled(Raised::native_argument_not_a_stem(
        false, position, &found,
    )))
}

/// `value` as a whole number from `minimum` to [`MAX_WHOLENUMBER`] (`util.index.whole`), or `None`.
pub(crate) fn whole_value(
    interp: &mut Interp,
    value: ObjRef,
    minimum: i64,
) -> Result<Option<i64>, Failure> {
    let number = match value.decode() {
        Decoded::SmallInt(number) => Some(number),
        _ => {
            let text = interp.required_string_value(value)?;
            Number::parse_bytes(&interp.to_text(text))
                .and_then(|number| number.int64_value(DIGITS64))
        }
    };
    Ok(number.filter(|number| (minimum..=MAX_WHOLENUMBER).contains(number)))
}

/// An optional argument that is a whole number from one up, and 88.905 for any other.
fn optional_positive(
    interp: &mut Interp,
    args: &[Option<ObjRef>],
    position: usize,
) -> Result<Option<i64>, Failure> {
    let Some(value) = args.get(position - 1).copied().flatten() else {
        return Ok(None);
    };
    match whole_value(interp, value, 1)? {
        Some(number) => Ok(Some(number)),
        None => {
            let found = interp.error_name_text(value)?;
            Err(marshalled(Raised::native_argument_not_positive(
                position, &found,
            )))
        }
    }
}

/// [`optional_positive`] for an argument that is required.
pub(super) fn positive(
    interp: &mut Interp,
    args: &[Option<ObjRef>],
    position: usize,
) -> Result<i64, Failure> {
    required(args, position)?;
    Ok(optional_positive(interp, args, position)?.expect("the argument is present"))
}

/// An optional argument that is a whole number from zero up, and 88.904 for any other.
fn optional_nonnegative(
    interp: &mut Interp,
    args: &[Option<ObjRef>],
    position: usize,
) -> Result<Option<i64>, Failure> {
    let Some(value) = args.get(position - 1).copied().flatten() else {
        return Ok(None);
    };
    match whole_value(interp, value, 0)? {
        Some(number) => Ok(Some(number)),
        None => {
            let found = interp.error_name_text(value)?;
            Err(marshalled(Raised::native_argument_not_nonnegative(
                position, &found,
            )))
        }
    }
}

/// The tail of the item `index`: the number in decimal.
fn index_tail(index: i64) -> Vec<u8> {
    index.to_string().into_bytes()
}

/// The value of the item `index`, `None` where it is unset or dropped. The stem's default never
/// answers.
fn element(interp: &Interp, stem: ObjRef, index: i64) -> Option<ObjRef> {
    interp.stem_object_tail(stem, &index_tail(index))
}

/// Assigns the item `index`.
fn set_element(interp: &mut Interp, stem: ObjRef, index: i64, value: ObjRef) {
    interp.stem_object_write(stem, &index_tail(index), value);
}

/// Assigns a whole number to the item `index`.
fn set_count(interp: &mut Interp, stem: ObjRef, index: i64, count: i64) {
    let value = answer(interp, count);
    set_element(interp, stem, index, value);
}

/// The value of the item `index`, or 40.924 where it has none.
fn item_at(interp: &Interp, stem: ObjRef, index: i64) -> Result<ObjRef, Failure> {
    element(interp, stem, index).ok_or_else(|| Raised::stem_element_unset(index).into())
}

/// The count that the tail `tail` of a stem array holds (`util.index.stemarray`), `None` where the
/// tail has no value. The count is read rounded to `digits` digits, which its magnitude may not
/// need more than, and anything else is 40.922. It can be below zero.
fn count_at(
    interp: &mut Interp,
    stem: ObjRef,
    tail: &[u8],
    digits: u32,
) -> Result<Option<i64>, Failure> {
    let Some(value) = interp.stem_object_tail(stem, tail) else {
        return Ok(None);
    };
    let number = match value.decode() {
        Decoded::SmallInt(number) => Some(number),
        _ => {
            // Reading it may run a method that takes it out of the stem.
            interp.roots.activity_mut().push_temp(value);
            let text = interp.required_string_value(value)?;
            Number::parse_bytes(&interp.to_text(text))
                .and_then(|number| number.int64_value(usize::cast_from(digits)))
        }
    };
    match number {
        Some(number) if number.unsigned_abs() < 10_u64.pow(digits) => Ok(Some(number)),
        _ => Err(Raised::stem_count_invalid().into()),
    }
}

/// The digits to which SysStemCopy, SysStemDelete and SysStemInsert read a count.
const COUNT_DIGITS: u32 = 18;

/// The digits to which SysStemSort reads a count.
const SORT_COUNT_DIGITS: u32 = 9;

/// The count of a stem array that has to have one, for the functions that change the array's
/// items by their number.
fn count_of(interp: &mut Interp, stem: ObjRef) -> Result<i64, Failure> {
    count_at(interp, stem, b"0", COUNT_DIGITS)?.ok_or_else(|| Raised::stem_count_invalid().into())
}

/// An option that is read by its first character, in either case: that character in upper case,
/// `default` for an omitted option and `None` for one that isn't among `letters`.
fn option_letter(given: Option<&[u8]>, default: u8, letters: &[u8]) -> Option<u8> {
    let Some(given) = given else {
        return Some(default);
    };
    given
        .first()
        .map(u8::to_ascii_uppercase)
        .filter(|letter| letters.contains(letter))
}

/// The most items that [`drop_items`] drops by their number, whether or not they have a value.
const DROPPED_BY_NUMBER: i64 = 4096;

/// Drops the items `first` to `last`. The range may be far larger than the stem, because the
/// items that SysStemDelete removes need not be there.
fn drop_items(interp: &mut Interp, stem: ObjRef, first: i64, last: i64) {
    if last - first < DROPPED_BY_NUMBER {
        for index in first..=last {
            interp.stem_drop_element(stem, &index_tail(index));
        }
        return;
    }
    let Some(Body::Stem { tails, .. }) = interp.heap.get(stem).map(|object| &object.body) else {
        return;
    };
    // A tail that EXPOSE took from another stem is listed here too, without a value.
    let dropped: Vec<Vec<u8>> = tails
        .in_order()
        .into_iter()
        .map(|(tail, _)| tail)
        .filter(|tail| item_number(tail).is_some_and(|index| (first..=last).contains(&index)))
        .map(<[u8]>::to_vec)
        .collect();
    for tail in dropped {
        interp.stem_drop_element(stem, &tail);
    }
}

/// The number of the item that `tail` is the tail of, `None` for any other tail: `01` and `+1` are
/// tails of their own.
fn item_number(tail: &[u8]) -> Option<i64> {
    let number = std::str::from_utf8(tail).ok()?.parse().ok()?;
    (index_tail(number) == tail).then_some(number)
}

/// `SysStemDelete(stem, start [, count])` (`util.sysstemdelete`).
pub(crate) fn delete(
    interp: &mut Interp,
    _name: &'static [u8],
    args: &[Option<ObjRef>],
) -> Result<ObjRef, Failure> {
    check_arity(args, 3)?;
    let stem = stem_argument(interp, args, 1)?;
    let start = positive(interp, args, 2)?;
    let removed = optional_positive(interp, args, 3)?.unwrap_or(1);

    // util.sysstemdelete.range
    let size = count_of(interp, stem)?;
    if size < 0 {
        return Err(Raised::stem_count_invalid().into());
    }
    let last = start + removed - 1;
    if last > size {
        return Err(Raised::stem_range(size).into());
    }

    // util.sysstemdelete.delete, and util.sysstemdelete.fail for an item without a value
    for index in last + 1..=size {
        // The error names the place that the item was to go to.
        let place = index - removed;
        let item = element(interp, stem, index).ok_or_else(|| Raised::stem_element_unset(place))?;
        set_element(interp, stem, place, item);
    }
    let left = size - removed;
    drop_items(interp, stem, left + 1, size);
    set_count(interp, stem, 0, left);
    Ok(answer(interp, 0))
}

/// `SysStemInsert(stem, position, value)` (`util.syssteminsert`).
pub(crate) fn insert(
    interp: &mut Interp,
    _name: &'static [u8],
    args: &[Option<ObjRef>],
) -> Result<ObjRef, Failure> {
    check_arity(args, 3)?;
    let stem = stem_argument(interp, args, 1)?;
    let position = positive(interp, args, 2)?;
    let value = required(args, 3)?;

    // util.syssteminsert.range
    let size = count_of(interp, stem)?;
    if position > size + 1 {
        return Err(Raised::stem_range(size).into());
    }

    // util.syssteminsert.insert, and util.syssteminsert.fail for an item without a value
    move_up(interp, stem, position, size, 1)?;
    set_element(interp, stem, position, value);
    set_count(interp, stem, 0, size + 1);
    Ok(answer(interp, 0))
}

/// Stores each of the items `first` to `last`, from the last one down, `places` higher, or lower
/// where `places` is below zero. An item without a value ends the move with 40.924.
fn move_up(
    interp: &mut Interp,
    stem: ObjRef,
    first: i64,
    last: i64,
    places: i64,
) -> Result<(), Failure> {
    for index in (first..=last).rev() {
        let item = item_at(interp, stem, index)?;
        set_element(interp, stem, index + places, item);
    }
    Ok(())
}

/// `SysStemCopy(fromstem, tostem [, from [, to [, count [, option]]]])` (`util.sysstemcopy`).
pub(crate) fn copy(
    interp: &mut Interp,
    _name: &'static [u8],
    args: &[Option<ObjRef>],
) -> Result<ObjRef, Failure> {
    check_arity(args, 6)?;
    let source = stem_argument(interp, args, 1)?;
    let target = stem_argument(interp, args, 2)?;
    let from = optional_positive(interp, args, 3)?.unwrap_or(1);
    let to = optional_positive(interp, args, 4)?.unwrap_or(1);
    let count = optional_nonnegative(interp, args, 5)?;
    let option = optional_text(interp, args, 6)?;
    let Some(option) = option_letter(option.as_deref(), b'O', b"IO") else {
        let given = option.unwrap_or_default();
        return Err(Raised::invalid_routine_option(
            "SysStemCopy",
            "sort type",
            "'I' or 'O'",
            &given,
        )
        .into());
    };

    // util.sysstemcopy.range
    let source_size = count_of(interp, source)?;
    let count = match count {
        Some(count) if source_size == 0 || from + count - 1 > source_size => {
            return Err(Raised::stem_range(source_size).into());
        }
        Some(count) => count,
        None => source_size - from + 1,
    };
    let target_size = count_at(interp, target, b"0", COUNT_DIGITS)?.unwrap_or(0);
    if to > target_size + 1 {
        return Err(Raised::stem_range(target_size).into());
    }

    // util.sysstemcopy.insert, where a count below zero moves the items down
    if option == b'I' {
        move_up(interp, target, to, target_size, count)?;
        set_count(interp, target, 0, target_size + count);
    }
    // util.sysstemcopy.copy, one item at a time because the two can be one stem
    // (util.sysstemcopy.same)
    for offset in 0..count {
        // The error counts from the first item to be copied, which is 0.
        let item = element(interp, source, from + offset)
            .ok_or_else(|| Raised::stem_element_unset(offset))?;
        set_element(interp, target, to + offset, item);
    }
    let last = to + count - 1;
    if option == b'O' && count > 0 && last > target_size {
        set_count(interp, target, 0, last);
    }
    Ok(answer(interp, 0))
}

/// The array that the first argument of SysStemSort names (`util.sysstemsort.name`): the stem and
/// what the tails of its count and its items start with. The stem is held until the call ends.
fn sorted_array(interp: &mut Interp, value: ObjRef) -> Result<(ObjRef, Vec<u8>), Failure> {
    if interp.is_stem_object(value) {
        return Ok((value, Vec::new()));
    }
    if let Some(text) = request_string_answer(interp, value)? {
        let name = interp.to_text(text).into_owned();
        let (symbol, rest) = match name.iter().position(|byte| *byte == b'.') {
            Some(period) => name.split_at(period + 1),
            None => (name.as_slice(), &b""[..]),
        };
        if let Some(stem) = interp.context_stem_named(symbol) {
            interp.roots.activity_mut().push_temp(stem);
            let mut prefix = rest.to_ascii_uppercase();
            if prefix.last().is_some_and(|last| *last != b'.') {
                prefix.push(b'.');
            }
            return Ok((stem, prefix));
        }
    }
    let found = interp.error_name_text(value)?;
    Err(Raised::stem_argument_unresolved(1, &found).into())
}

/// What SysStemSort compares of an item (`util.sysstemsort.cols`). The order of the variants is
/// the rule's: an item that ends before the first column is less than one that doesn't.
#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
enum SortKey<T> {
    /// The item ends before the first column, and has this length.
    Short(usize),
    /// The bytes of the item in the columns.
    Columns(T),
}

/// The columns that SysStemSort compares, counted from 1, and whether it ignores case.
struct Columns {
    first: usize,
    /// The last column, or `None` for the end of each item.
    last: Option<usize>,
    caseless: bool,
}

impl Columns {
    /// The key of an item. The bytes of it go to the end of `bytes`, and the key says where.
    fn key(&self, item: &[u8], bytes: &mut Vec<u8>) -> SortKey<Range<usize>> {
        if item.len() < self.first {
            return SortKey::Short(item.len());
        }
        let start = bytes.len();
        let end = self.last.map_or(item.len(), |last| last.min(item.len()));
        bytes.extend_from_slice(&item[self.first - 1..end]);
        if self.last == Some(item.len() + 1) {
            bytes.push(0);
        }
        if self.caseless {
            bytes[start..].make_ascii_uppercase();
        }
        SortKey::Columns(start..bytes.len())
    }
}

/// The string that an item becomes (`util.sysstemsort.items`), which may run a method of it. Both
/// are held until the call ends.
fn string_item(interp: &mut Interp, item: ObjRef) -> Result<ObjRef, Failure> {
    interp.roots.activity_mut().push_temp(item);
    let mut string = interp.required_string_value(item)?;
    if !interp.is_string_valued(string) {
        // An object that is read as a string without running a method is its own answer.
        let text = interp.to_text(string).into_owned();
        string = interp.text_built(text);
    }
    interp.roots.activity_mut().push_temp(string);
    Ok(string)
}

/// `SysStemSort(stem [, order [, type [, start [, end [, firstcol [, lastcol]]]]]])`
/// (`util.sysstemsort`).
pub(crate) fn sort(
    interp: &mut Interp,
    _name: &'static [u8],
    args: &[Option<ObjRef>],
) -> Result<ObjRef, Failure> {
    check_arity(args, 7)?;
    let name = required(args, 1)?;
    let order = optional_text(interp, args, 2)?;
    let case = optional_text(interp, args, 3)?;
    let start = optional_positive(interp, args, 4)?.unwrap_or(1);
    let end = optional_positive(interp, args, 5)?;
    let first_column = optional_positive(interp, args, 6)?.unwrap_or(1);
    let last_column = optional_positive(interp, args, 7)?;
    let (stem, prefix) = sorted_array(interp, name)?;
    let Some(direction) = option_letter(order.as_deref(), b'A', b"AD") else {
        let given = order.unwrap_or_default();
        return Err(Raised::invalid_routine_option(
            "SysStemSort",
            "sort order",
            "'A' or 'D'",
            &given,
        )
        .into());
    };
    let Some(case) = option_letter(case.as_deref(), b'C', b"CI") else {
        let given = case.unwrap_or_default();
        return Err(Raised::invalid_routine_option(
            "SysStemSort",
            "sort type",
            "'C' or 'I'",
            &given,
        )
        .into());
    };
    if let Some(end) = end.filter(|end| start > *end) {
        return Err(Raised::arguments_out_of_order("last", end, "first", start).into());
    }
    if let Some(last) = last_column.filter(|last| first_column > *last) {
        return Err(Raised::arguments_out_of_order(
            "last column",
            last,
            "first column",
            first_column,
        )
        .into());
    }

    // util.sysstemsort.range
    let tail_of = |index: i64| [prefix.as_slice(), &index_tail(index)].concat();
    let size = count_at(interp, stem, &tail_of(0), SORT_COUNT_DIGITS)?
        .filter(|size| *size >= 0)
        .ok_or_else(Raised::stem_count_invalid)?;
    if size == 0 {
        return Ok(answer(interp, 0));
    }
    let end = end.filter(|end| *end != MAX_WHOLENUMBER).unwrap_or(size);
    if start > size || end > size {
        return Err(Raised::stem_range(size).into());
    }

    // Every item is read before one is written, so that a call that fails changes none
    // (util.sysstemsort.items).
    let columns = Columns {
        // No item is longer than `usize::MAX`.
        first: usize::try_from(first_column).unwrap_or(usize::MAX),
        last: last_column.map(|last| usize::try_from(last).unwrap_or(usize::MAX)),
        caseless: case == b'I',
    };
    let mut bytes = Vec::new();
    let mut read = Vec::new();
    for index in start..=end {
        let item = interp
            .stem_object_tail(stem, &tail_of(index))
            .ok_or_else(|| Raised::stem_element_unset(index))?;
        let item = string_item(interp, item)?;
        let key = columns.key(&interp.to_text(item), &mut bytes);
        read.push((key, item));
    }

    // util.sysstemsort.compare: the order of slices of bytes is that of the byte values, with a
    // slice before the longer ones that it starts. Turning the comparison round for `D` leaves
    // equal items as they are.
    let mut items: Vec<(SortKey<&[u8]>, ObjRef)> = read
        .into_iter()
        .map(|(key, item)| match key {
            SortKey::Short(length) => (SortKey::Short(length), item),
            SortKey::Columns(place) => (SortKey::Columns(&bytes[place]), item),
        })
        .collect();
    if direction == b'A' {
        items.sort_by(|(left, _), (right, _)| left.cmp(right));
    } else {
        items.sort_by(|(left, _), (right, _)| right.cmp(left));
    }
    for (index, (_, item)) in (start..=end).zip(items) {
        interp.stem_object_write(stem, &tail_of(index), item);
    }
    Ok(answer(interp, 0))
}

/// `SysDumpVariables([file])`: every variable of the caller's, a line each
/// as `Name=NAME, Value='value'`, and after a stem's own line one per tail
/// that holds a value, which ends in CR LF where a simple variable's ends in
/// LF. Appended to `file`, or written to standard output.
///
/// A file that will not open is 40.1.
pub(crate) fn dump_variables(
    interp: &mut Interp,
    name: &'static [u8],
    args: &[Option<ObjRef>],
) -> Result<ObjRef, Failure> {
    check_arity(args, 1)?;
    let target = optional_text(interp, args, 1)?;
    let mut file = match target {
        None => None,
        Some(text) => {
            let path = crate::builtin::platform::qualify_name(interp, c_string(&text));
            let opened = std::fs::OpenOptions::new()
                .append(true)
                .create(true)
                .open(os_path(&path));
            match opened {
                Ok(file) => Some(file),
                Err(_) => {
                    return Err(Raised::routine_failed(&name.to_ascii_uppercase()).into());
                }
            }
        }
    };
    let variables = if interp.routine_has_caller() {
        crate::dispatch::context::local_variable_entries(interp, 0)?
    } else {
        Default::default()
    };
    for (_, value) in &variables {
        interp.roots.activity_mut().push_temp(*value);
    }
    for (variable, value) in variables {
        if variable.last() == Some(&b'.') && interp.is_stem_object(value) {
            let own = interp.stem_own_value(value);
            dump_line(interp, &mut file, &variable, own, b"\n")?;
            let tails = interp.stem_live_tails(value);
            for (_, held) in &tails {
                interp.roots.activity_mut().push_temp(*held);
            }
            for (tail, held) in tails {
                let mut compound = variable.clone();
                compound.extend_from_slice(&tail);
                dump_line(interp, &mut file, &compound, held, b"\r\n")?;
            }
        } else {
            dump_line(interp, &mut file, &variable, value, b"\n")?;
        }
    }
    Ok(answer(interp, 0))
}

/// Writes one `Name=..., Value='...'` line to `file`, or to standard output
/// where there is none, as soon as the value's string value is in hand: a
/// `STRING` method's own output lands between the lines.
fn dump_line(
    interp: &mut Interp,
    file: &mut Option<std::fs::File>,
    name: &[u8],
    value: ObjRef,
    end: &[u8],
) -> Result<(), Failure> {
    let text = interp.required_string_value(value)?;
    let mut line = b"Name=".to_vec();
    line.extend_from_slice(name);
    line.extend_from_slice(b", Value='");
    line.extend_from_slice(&interp.to_text(text));
    line.extend_from_slice(b"'");
    line.extend_from_slice(end);
    match file {
        Some(file) => {
            use std::io::Write as _;
            // A failed write is ignored.
            let _ = file.write_all(&line);
        }
        None => interp.write_out(&line),
    }
    Ok(())
}

#[cfg(test)]
mod array_tests;
#[cfg(test)]
mod tests;
