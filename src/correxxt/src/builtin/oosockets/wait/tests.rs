use std::time::Duration;

use correxxt_api::callbacks::Surface as _;
use correxxt_core::ObjRef;

use super::{EndMark, Wait, park, take};
use crate::{Failure, Interp};

/// A native method that makes an `Array` no one else holds, waits a fifth
/// of a second with it as the wait's kept object, and answers it.
pub(crate) fn keep_across_wait(
    interp: &mut Interp,
    _receiver: ObjRef,
    _scope: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let item = interp.text(b"kept");
    let frame = interp.roots.activity_mut().push_frame();
    interp.roots.activity_mut().push_temp(item);
    let kept = interp.new_array(&[Some(item), Some(item)]);
    interp.roots.activity_mut().pop_frame(frame);
    let deadline = interp.now() + Duration::from_millis(200);
    park(
        interp,
        Wait {
            polls: Vec::new(),
            deadline: Some(deadline),
            mark: EndMark::unregistered(),
            kept,
        },
        Box::new(()),
        |interp, kept| {
            take(interp)?;
            Ok(Some(kept))
        },
    )
}

/// **The object a wait keeps survives collections during the wait**: run
/// collecting at every allocation while another activity allocates, the
/// native's fresh `Array` comes back whole.
#[test]
fn a_kept_object_survives_the_wait() {
    if !crate::builtin::oosockets::on_this_channel() {
        return;
    }
    let _turn = crate::builtin::oosockets::lookup::tests::turn();
    let program = br#"
m = .Keeper~new~start("keep")
do i = 1 to 200 while \m~completed
  x = .array~of(i, i || "x", .array~new(3))
  call SysSleep 0.005
end
a = m~result
say a~items a[1] a[2]
::class Keeper
::method keep external "LIBRARY oosockets Test_keepAcrossWait"
"#;
    let outcome = crate::run_program_collect_every_alloc(
        "/t.rex",
        program.to_vec(),
        crate::Invocation::none(),
    );
    assert_eq!(
        (
            outcome.exit_code,
            String::from_utf8_lossy(&outcome.stdout).into_owned(),
            String::from_utf8_lossy(&outcome.stderr).into_owned(),
        ),
        (0, "2 kept kept\n".to_owned(), String::new())
    );
}
