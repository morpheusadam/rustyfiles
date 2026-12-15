//! The Windows assistant: a chat window that changes Windows and Rufy settings for the user, by calling a fixed list of functions
//! (`tools`) through Gemini or an OpenAI-compatible service (`provider`). It is off until switched on in Settings (`page`).
//!
//! It runs as a process of its own (`rustyfiles.exe --assistant`): the file manager carries none of it in memory, and closing the
//! window ends the process.

mod config;
pub mod page;
mod provider;
mod tools;
mod window;

pub const ARG: &str = "--assistant";
/// The pipe name of the single running window: a second launch sends it this and comes forward instead of opening another.
const APP: &str = "assistant";

/// The `--assistant` process.
pub fn run() {
    let _guard = match rf_win::single_instance::acquire_app(APP, "focus") {
        rf_win::single_instance::Role::Primary(g) => g,
        // (the running window was told to come forward)
        rf_win::single_instance::Role::Forwarded => return,
    };
    rf_win::single_instance::serve_app(APP, |_| window::ask_for_focus());
    gpui_kit::application().with_assets(gpui_kit::assets::AllAssets).run(move |cx| {
        rf_win::shell::mark_ui_thread();
        gpui_kit::init(cx);
        let settings = crate::settings::Settings::load();
        crate::i18n::set(settings.language);
        cx.set_global(settings);
        crate::settings::apply_component_theme(cx);
        window::open(cx);
    });
}
