use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use std::mem::size_of;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::ptr;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicPtr, Ordering};

use w2r_abi::*;

use crate::hud::Hud;
use crate::model::{Attack, Tallies};

type ApplyDamage = unsafe extern "C" fn(*mut c_void, *mut c_void, u32);
type KillCredit = unsafe extern "C" fn(u8, *const u8);
type UnitCreate = unsafe extern "C" fn(u32, u32, u32, u32) -> *mut c_void;
type HudUnitInfo = unsafe extern "C" fn(i32, i32, i32, i32, i32, i32);

// UnitCreate assigns the creation serial. KillCredit reads the type and owner.
// Layout verified for builds 1.0.2.2818, 1.0.2.3110 and 1.0.2.3117.
const UNIT_SERIAL_OFFSET: usize = 0x14;
const UNIT_TYPE_OFFSET: usize = 0x27;
const UNIT_OWNER_OFFSET: usize = 0x2c;
const MATCH_EVENTS: [W2rEventId; 3] = [W2R_EVT_MATCH_START, W2R_EVT_MATCH_END, W2R_EVT_GAME_MODE];

static ORIGINAL_DAMAGE: AtomicPtr<c_void> = AtomicPtr::new(ptr::null_mut());
static ORIGINAL_CREDIT: AtomicPtr<c_void> = AtomicPtr::new(ptr::null_mut());
static ORIGINAL_CREATE: AtomicPtr<c_void> = AtomicPtr::new(ptr::null_mut());
static ORIGINAL_HUD: AtomicPtr<c_void> = AtomicPtr::new(ptr::null_mut());
static IN_MATCH: AtomicBool = AtomicBool::new(false);
static REPLAY_ACTIVE: AtomicBool = AtomicBool::new(false);
static TALLIES: Mutex<Option<Tallies>> = Mutex::new(None);

struct Runtime {
    host: *const W2rHost,
    selection: W2rHandle,
    selection_count: W2rHandle,
    hud: Hud,
    hooks: Vec<W2rHandle>,
}

thread_local! {
    static RUNTIME: RefCell<Option<Runtime>> = const { RefCell::new(None) };
    static ATTACK: Cell<Option<Attack>> = const { Cell::new(None) };
}

fn text(value: &str) -> W2rStr {
    W2rStr {
        ptr: value.as_ptr().cast(),
        len: value.len() as u32,
    }
}

pub(crate) fn status(result: W2rStatus) -> Result<(), W2rStatus> {
    if result == W2R_OK {
        Ok(())
    } else {
        Err(result)
    }
}

pub(crate) fn symbol(host: &W2rHost, name: &str) -> Result<W2rHandle, W2rStatus> {
    let mut handle = 0;
    status(unsafe { (host.symbol_lookup)(host.token, text(name), &mut handle) })?;
    Ok(handle)
}

fn setup(host: &W2rHost, runtime: &mut Runtime) -> Result<(), W2rStatus> {
    let hooks = [
        (
            "ApplyDamage",
            damage_detour as *mut c_void,
            &ORIGINAL_DAMAGE,
        ),
        ("KillCredit", credit_detour as *mut c_void, &ORIGINAL_CREDIT),
        ("UnitCreate", create_detour as *mut c_void, &ORIGINAL_CREATE),
        ("HudUnitInfo", hud_detour as *mut c_void, &ORIGINAL_HUD),
    ];
    let handles = [
        symbol(host, hooks[0].0)?,
        symbol(host, hooks[1].0)?,
        symbol(host, hooks[2].0)?,
        symbol(host, hooks[3].0)?,
    ];

    for ((name, detour, original), target) in hooks.into_iter().zip(handles) {
        let mut handle = 0;
        // The host writes the original function pointer before the detour goes live.
        let code = unsafe {
            (host.hook_install)(host.token, target, detour, original.as_ptr(), &mut handle)
        };
        if let Err(code) = status(code) {
            unsafe {
                (host.log)(
                    host.token,
                    W2R_LOG_ERROR,
                    text(&format!("Could not hook {name}: {code}")),
                )
            };
            return Err(code);
        }
        runtime.hooks.push(handle);
    }

    for event in MATCH_EVENTS {
        status(unsafe { (host.subscribe)(host.token, event) })?;
    }
    Ok(())
}

fn cleanup(runtime: Runtime) {
    IN_MATCH.store(false, Ordering::Release);
    REPLAY_ACTIVE.store(false, Ordering::Release);
    if let Some(host) = unsafe { runtime.host.as_ref() } {
        for event in MATCH_EVENTS {
            unsafe { (host.unsubscribe)(host.token, event) };
        }
        for hook in runtime.hooks.into_iter().rev() {
            unsafe { (host.hook_remove)(host.token, hook) };
        }
    }
    if let Ok(mut tallies) = TALLIES.lock() {
        *tallies = None;
    }
}

unsafe extern "C" fn damage_detour(attacker: *mut c_void, target: *mut c_void, damage: u32) {
    let address = ORIGINAL_DAMAGE.load(Ordering::Acquire);
    if address.is_null() {
        return;
    }
    let original: ApplyDamage = unsafe { std::mem::transmute(address) };
    let attack = Attack::new(attacker as usize, target as usize, damage);
    // Recursive damage gets its own context. KillCredit only supplies a player and victim.
    let previous = ATTACK.try_with(|slot| slot.replace(attack)).ok();
    unsafe { original(attacker, target, damage) };
    if let Some(previous) = previous {
        let _ = ATTACK.try_with(|slot| slot.set(previous));
    }
}

unsafe extern "C" fn credit_detour(owner: u8, victim: *const u8) {
    let address = ORIGINAL_CREDIT.load(Ordering::Acquire);
    if address.is_null() {
        return;
    }
    let original: KillCredit = unsafe { std::mem::transmute(address) };
    unsafe { original(owner, victim) };

    let _ = catch_unwind(AssertUnwindSafe(|| {
        if !IN_MATCH.load(Ordering::Acquire) || victim.is_null() {
            return;
        }
        let attack = ATTACK.try_with(|slot| {
            let attack = slot.get().filter(|attack| attack.target == victim as usize);
            if attack.is_some() {
                slot.set(None);
            }
            attack
        });
        let Ok(Some(attack)) = attack else { return };
        // KillCredit has just read this same live unit. Destruction happens after it returns.
        let victim_type = unsafe { victim.add(UNIT_TYPE_OFFSET).read() };
        let victim_owner = unsafe { victim.add(UNIT_OWNER_OFFSET).read() };
        if let Ok(mut state) = TALLIES.lock() {
            if let Some(tallies) = state.as_mut() {
                tallies.credit(attack, victim as usize, owner, victim_owner, victim_type);
            }
        }
    }));
}

unsafe extern "C" fn create_detour(x: u32, y: u32, unit_type: u32, owner: u32) -> *mut c_void {
    let address = ORIGINAL_CREATE.load(Ordering::Acquire);
    if address.is_null() {
        return ptr::null_mut();
    }
    let original: UnitCreate = unsafe { std::mem::transmute(address) };
    let unit = unsafe { original(x, y, unit_type, owner) };
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if !unit.is_null() {
            if let Ok(mut state) = TALLIES.lock() {
                if let Some(tallies) = state.as_mut() {
                    tallies.unit_created(unit as usize);
                }
            }
        }
    }));
    unit
}

fn selected_unit(
    host: &W2rHost,
    selection: W2rHandle,
    selection_count: W2rHandle,
) -> Option<(usize, u8)> {
    let mut count = 0u8;
    status(unsafe {
        (host.symbol_read)(
            host.token,
            selection_count,
            0,
            ptr::from_mut(&mut count).cast(),
            1,
        )
    })
    .ok()?;
    if count != 1 {
        return None;
    }

    // The stock HUD supplies the selected unit, including targets the player can inspect
    // without controlling them. Require a match in the SDK's visibility-filtered results.
    let mut unit = ptr::null::<u8>();
    status(unsafe {
        (host.symbol_read)(
            host.token,
            selection,
            0,
            ptr::from_mut(&mut unit).cast(),
            size_of::<*const u8>() as u32,
        )
    })
    .ok()?;
    if unit.is_null() {
        return None;
    }
    let (owner, type_id, serial) = unsafe {
        (
            unit.add(UNIT_OWNER_OFFSET).read(),
            unit.add(UNIT_TYPE_OFFSET).read(),
            unit.add(UNIT_SERIAL_OFFSET).cast::<u32>().read_unaligned(),
        )
    };
    if owner >= 15 {
        return None;
    }

    let query = W2rUnitQuery {
        struct_size: size_of::<W2rUnitQuery>() as u32,
        owners: 1 << owner,
        type_id: u32::from(type_id),
        flags_all: 0,
        flags_none: 0,
    };
    let mut units = [W2rUnit::default(); 256];
    let mut total = 0;
    status(unsafe {
        (host.units_query)(
            host.token,
            &query,
            units.as_mut_ptr(),
            units.len() as u32,
            &mut total,
        )
    })
    .ok()?;
    let visible = &units[..(total as usize).min(units.len())];
    visible_unit(visible, owner, type_id, serial).then_some((unit as usize, owner))
}

fn visible_unit(units: &[W2rUnit], owner: u8, type_id: u8, serial: u32) -> bool {
    // The Guard and Cannon Tower IDs are paired Human/Orc in the game data.
    let (required_flags, excluded_flags) = if matches!(type_id, 96..=99) {
        (W2R_UNIT_BUILDING | W2R_UNIT_FINISHED, 0)
    } else {
        (0, W2R_UNIT_BUILDING)
    };
    units.iter().any(|unit| {
        unit.owner == u32::from(owner)
            && unit.type_id == u32::from(type_id)
            && unit.serial == serial
            && unit.hp > 0
            && unit.flags & required_flags == required_flags
            && unit.flags & excluded_flags == 0
    })
}

unsafe extern "C" fn hud_detour(slot: i32, x: i32, y: i32, columns: i32, style: i32, view: i32) {
    let address = ORIGINAL_HUD.load(Ordering::Acquire);
    if address.is_null() {
        return;
    }
    let original: HudUnitInfo = unsafe { std::mem::transmute(address) };
    unsafe { original(slot, x, y, columns, style, view) };

    let _ = catch_unwind(AssertUnwindSafe(|| {
        if slot != 0 || !IN_MATCH.load(Ordering::Acquire) {
            return;
        }
        RUNTIME.with(|runtime| {
            let runtime = runtime.borrow();
            let Some(runtime) = runtime.as_ref() else {
                return;
            };
            let Some(host) = (unsafe { runtime.host.as_ref() }) else {
                return;
            };
            let Some((unit, owner)) =
                selected_unit(host, runtime.selection, runtime.selection_count)
            else {
                return;
            };
            let kills = TALLIES
                .lock()
                .ok()
                .and_then(|state| state.as_ref().map(|tallies| tallies.count(unit, owner)))
                .unwrap_or(0);
            unsafe { runtime.hud.draw(host, y, kills) };
        });
    }));
}

fn reset_match(active: bool) {
    if let Ok(mut state) = TALLIES.lock() {
        if let Some(tallies) = state.as_mut() {
            tallies.clear();
        }
    }
    IN_MATCH.store(active, Ordering::Release);
}

fn playback_mode(replay: bool) {
    let was_replay = REPLAY_ACTIVE.swap(replay, Ordering::AcqRel);
    // The host announces every playback start. Ordinary lobby mode changes
    // must not clear the tallies of a live match.
    if replay || was_replay {
        reset_match(replay);
    }
}

unsafe extern "C" fn on_event(event: *const W2rEvent) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        let Some(event) = (unsafe { event.as_ref() }) else {
            return;
        };
        match event.id {
            W2R_EVT_MATCH_START => reset_match(true),
            W2R_EVT_MATCH_END => {
                REPLAY_ACTIVE.store(false, Ordering::Release);
                reset_match(false);
            }
            W2R_EVT_GAME_MODE => {
                let mode = event.payload.cast::<W2rEvtGameMode>();
                if !mode.is_null()
                    && unsafe { ptr::addr_of!((*mode).struct_size).read() }
                        >= size_of::<W2rEvtGameMode>() as u32
                {
                    playback_mode(unsafe { (*mode).flags } & W2R_GAME_MODE_REPLAY != 0);
                }
            }
            _ => {}
        }
    }));
}

unsafe extern "C" fn on_load(host: *const W2rHost) -> W2rStatus {
    catch_unwind(AssertUnwindSafe(|| {
        if host.is_null()
            || unsafe { ptr::addr_of!((*host).struct_size).read() } < W2R_HOST_UNITS_SIZE
        {
            return W2R_E_UNSUPPORTED;
        }
        let host = unsafe { &*host };
        let hud_setup = || {
            Ok((
                symbol(host, "HudSelectedUnit")?,
                symbol(host, "HudSelectionCount")?,
                Hud::resolve(host)?,
            ))
        };
        let (selection, selection_count, hud) = match hud_setup() {
            Ok(parts) => parts,
            Err(code) => {
                unsafe {
                    (host.log)(
                        host.token,
                        W2R_LOG_ERROR,
                        text(&format!("Unit Veterancy HUD symbols unavailable: {code}")),
                    )
                };
                return code;
            }
        };
        let mut runtime = Runtime {
            host,
            selection,
            selection_count,
            hud,
            hooks: Vec::with_capacity(4),
        };
        if let Err(code) = setup(host, &mut runtime) {
            unsafe {
                (host.log)(
                    host.token,
                    W2R_LOG_ERROR,
                    text(&format!("Unit Veterancy setup failed: {code}")),
                )
            };
            cleanup(runtime);
            return code;
        }
        if let Ok(mut state) = TALLIES.lock() {
            *state = Some(Tallies::default());
        }
        RUNTIME.with(|slot| slot.replace(Some(runtime)));
        unsafe { (host.log)(host.token, W2R_LOG_INFO, text("Unit Veterancy ready")) };
        W2R_OK
    }))
    .unwrap_or(W2R_E_STATE)
}

unsafe extern "C" fn on_unload() {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if let Some(runtime) = RUNTIME.with(|slot| slot.replace(None)) {
            cleanup(runtime);
        }
    }));
}

static PLUGIN: W2rPlugin = W2rPlugin {
    struct_size: W2R_PLUGIN_V1_SIZE,
    on_load: Some(on_load),
    on_event: Some(on_event),
    on_ui: None,
    on_unload: Some(on_unload),
};

#[unsafe(no_mangle)]
pub extern "C" fn w2r_plugin_main(_host: *const W2rHost) -> *const W2rPlugin {
    &PLUGIN
}

#[cfg(test)]
mod tests {
    use super::*;

    unsafe extern "C" fn mock_damage(_: *mut c_void, victim: *mut c_void, _: u32) {
        unsafe { credit_detour(0, victim.cast()) };
        unsafe { credit_detour(0, victim.cast()) };
    }

    unsafe extern "C" fn mock_credit(_: u8, _: *const u8) {}

    unsafe extern "C" fn mock_create(x: u32, _: u32, _: u32, _: u32) -> *mut c_void {
        x as usize as *mut c_void
    }

    #[test]
    fn stock_selection_can_match_a_visible_opponent_without_the_selected_flag() {
        let opponent = W2rUnit {
            owner: 3,
            type_id: 1,
            serial: 42,
            hp: 20,
            ..W2rUnit::default()
        };
        assert!(visible_unit(&[opponent], 3, 1, 42));
        assert!(!visible_unit(&[], 3, 1, 42));
        assert!(!visible_unit(&[opponent], 3, 1, 43));
        assert!(!visible_unit(&[W2rUnit { hp: 0, ..opponent }], 3, 1, 42));
        assert!(!visible_unit(
            &[W2rUnit {
                flags: W2R_UNIT_BUILDING,
                ..opponent
            }],
            3,
            1,
            42
        ));
    }

    #[test]
    fn completed_guard_and_cannon_towers_can_show_kills_for_both_factions() {
        let mut tower = W2rUnit {
            owner: 3,
            serial: 42,
            hp: 100,
            ..W2rUnit::default()
        };
        for type_id in [96, 97, 98, 99] {
            tower.type_id = u32::from(type_id);
            tower.flags = W2R_UNIT_BUILDING | W2R_UNIT_FINISHED;
            assert!(visible_unit(&[tower], 3, type_id, 42));
            tower.flags = W2R_UNIT_BUILDING;
            assert!(!visible_unit(&[tower], 3, type_id, 42));
        }
        tower.type_id = 94;
        tower.flags = W2R_UNIT_BUILDING | W2R_UNIT_FINISHED;
        assert!(!visible_unit(&[tower], 3, 94, 42));
    }

    #[test]
    fn damage_hook_attributes_only_one_credit_and_create_clears_reused_slot() {
        ORIGINAL_DAMAGE.store(mock_damage as *mut c_void, Ordering::Release);
        ORIGINAL_CREDIT.store(mock_credit as *mut c_void, Ordering::Release);
        ORIGINAL_CREATE.store(mock_create as *mut c_void, Ordering::Release);
        IN_MATCH.store(true, Ordering::Release);
        *TALLIES.lock().unwrap() = Some(Tallies::default());

        let mut attacker = 0u8;
        let address = ptr::from_mut(&mut attacker);
        let mut victim = [0u8; UNIT_OWNER_OFFSET + 1];
        victim[UNIT_OWNER_OFFSET] = 1;
        unsafe {
            credit_detour(0, victim.as_ptr());
            damage_detour(address.cast(), victim.as_mut_ptr().cast(), 20);
        }
        let kills = || {
            TALLIES
                .lock()
                .unwrap()
                .as_ref()
                .unwrap()
                .count(address as usize, 0)
        };
        assert_eq!(kills(), 1);
        playback_mode(false);
        assert_eq!(kills(), 1);
        playback_mode(true);
        assert_eq!(kills(), 0);
        unsafe { damage_detour(address.cast(), victim.as_mut_ptr().cast(), 20) };
        assert_eq!(kills(), 1);
        playback_mode(false);
        assert_eq!(kills(), 0);
        assert!(!IN_MATCH.load(Ordering::Acquire));
        reset_match(true);
        unsafe { damage_detour(address.cast(), victim.as_mut_ptr().cast(), 20) };

        let recycled = unsafe { create_detour(address as u32, 0, 0, 0) };
        assert_eq!(recycled, address.cast());
        assert_eq!(kills(), 0);
        IN_MATCH.store(false, Ordering::Release);
        *TALLIES.lock().unwrap() = None;
    }
}
