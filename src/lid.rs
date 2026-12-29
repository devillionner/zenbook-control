//! "Stay awake with the lid closed": the lid action of the active power plan set to "do nothing".
//! What each plan had before is kept in the config and put back when this is turned off.
use crate::plan::pc;
use crate::saver::{active_plan, guid};
use std::collections::BTreeMap;
use windows::Win32::System::Power::{PowerReadACValueIndex, PowerReadDCValueIndex};

const SUB_BUTTONS: &str = "4f971e89-eebd-4455-a8de-9e59040e7347";
const LIDACTION: &str = "5ca83367-6e45-459f-a27b-476b1d01c936";
/// lid action "do nothing", on the charger and on the battery
pub const OPEN: (u32, u32) = (0, 0);

/// Plan GUID -> (AC, DC) lid action from before.
pub type Saved = BTreeMap<String, (u32, u32)>;

/// (AC, DC) lid action of a plan.
fn read(plan: &str) -> Option<(u32, u32)> {
    let (plan, sub, set) = (guid(plan)?, guid(SUB_BUTTONS)?, guid(LIDACTION)?);
    let (mut ac, mut dc) = (0u32, 0u32);
    let ra = unsafe { PowerReadACValueIndex(None, Some(&plan), Some(&sub), Some(&set), &mut ac) };
    let rd = unsafe { PowerReadDCValueIndex(None, Some(&plan), Some(&sub), Some(&set), &mut dc) };
    (ra.is_ok() && rd == 0).then_some((ac, dc))
}

fn write(plan: &str, (ac, dc): (u32, u32)) -> bool {
    let set = |kind, v: u32| pc(&[kind, plan, SUB_BUTTONS, LIDACTION, &v.to_string()]);
    let ok = set("/setacvalueindex", ac) & set("/setdcvalueindex", dc) & pc(&["/setactive", "SCHEME_CURRENT"]);
    ok && read(plan) == Some((ac, dc))
}

/// The lid action of the active plan now.
pub fn now() -> Option<(u32, u32)> {
    read(&active_plan()?)
}

/// Remember what the active plan has. A value already remembered is never replaced, so a
/// second call or a restart cannot overwrite it with our own "do nothing".
/// Returns the plan and whether it is new. Save the config before `open`.
pub fn remember(saved: &mut Saved) -> Option<(String, bool)> {
    let plan = active_plan()?;
    if saved.contains_key(&plan) {
        return Some((plan, false));
    }
    saved.insert(plan.clone(), read(&plan)?);
    Some((plan, true))
}

pub fn open(plan: &str) -> bool {
    read(plan) == Some(OPEN) || write(plan, OPEN)
}

/// Put every plan back as it was. What fails stays in `saved`.
pub fn restore(saved: &mut Saved) -> bool {
    // a plan that no longer exists has nothing to put back
    // one that already has its old value needs no powercfg call, which may be what fails
    saved.retain(|plan, v| read(plan).is_some_and(|now| now != *v && !write(plan, *v)));
    saved.is_empty()
}
