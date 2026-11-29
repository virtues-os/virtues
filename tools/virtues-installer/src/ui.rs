//! Output helpers shared across modules.
//!
//! Thin layer over `cliclack` and `console`. The point is consistency: one
//! place for the section-header format, the success/warn/error iconography,
//! the indent rules. Modules that need a custom prompt go through cliclack
//! directly; everything else uses these.

use console::style;
use std::process;
use std::sync::Mutex;

use crate::brand;

/// Print a top-level section header (e.g. "∴ Installing").
pub fn section(title: &str) {
    println!();
    println!("  {}  {}", style(brand::mark()).bold().green(), style(title).bold());
}

/// A successful step under the current section.
pub fn ok(msg: &str) {
    println!("  {}  {}", style("✓").green(), msg);
}

/// A skipped/no-op step ("already configured").
pub fn skip(msg: &str) {
    println!("  {}  {}", style("·").dim(), style(msg).dim());
}

/// Advice a step printed that the person still needs when the install ends.
static KEPT: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// A skipped step whose advice decides whether pairing works, so the end of
/// the install says it again ([`kept_advice`]). A step prints where it
/// happens, which is many lines above the pairing code.
pub fn skip_and_keep(msg: &str) {
    skip(msg);
    KEPT.lock().unwrap_or_else(|e| e.into_inner()).push(msg.to_string());
}

/// What [`skip_and_keep`] kept, taken out.
pub fn kept_advice() -> Vec<String> {
    std::mem::take(&mut *KEPT.lock().unwrap_or_else(|e| e.into_inner()))
}

/// A non-fatal warning.
pub fn warn(msg: &str) {
    println!("  {}  {}", style("⚠").yellow(), style(msg).yellow());
}

/// Fatal error — print + exit with non-zero code. Never returns.
pub fn die(msg: &str) -> ! {
    eprintln!();
    eprintln!("  {}  {}", style("✖").red().bold(), style(msg).red());
    eprintln!();
    process::exit(1);
}

