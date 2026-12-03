#[cfg(any(test, all(target_os = "windows", target_arch = "x86")))]
mod model;

#[cfg(all(target_os = "windows", target_arch = "x86"))]
mod plugin;

#[cfg(all(target_os = "windows", target_arch = "x86"))]
mod hud;
