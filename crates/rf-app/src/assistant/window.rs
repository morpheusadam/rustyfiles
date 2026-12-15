//! The assistant's chat window: a small dark glass card at the right edge of the screen. It is its own process (`--assistant`),
//! so closing it frees everything; nothing of it stays in the file manager's memory.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::config::Config;
use super::provider::{self, Call, Reply, Turn};
use super::tools::{self, Action};

const W: f32 = 400.;
const H: f32 = 600.;
/// How many times the model may call functions after one message of the user's before the chat stops it (a loop guard).
const MAX_ROUNDS: u8 = 6;

/// Set by the pipe thread when a second launch asks for the window; the window's own loop sees it and comes forward.
static FOCUS: AtomicBool = AtomicBool::new(false);

pub fn ask_for_focus() {
    FOCUS.store(true, Ordering::SeqCst);
}

// Fixed colours: the window is always dark glass, whatever the app's theme is.
const CARD: u32 = 0x14161cd9;
const EDGE: u32 = 0xffffff26;
const TEXT: u32 = 0xf2f4f8ff;
const DIM: u32 = 0xaab0bcff;
const BUBBLE_ME: u32 = 0x3b6cf0e6;
const BUBBLE_BOT: u32 = 0xffffff1a;
const LOG: u32 = 0xffffff0d;
const ERR: u32 = 0xff7a7aff;
const GREEN: u32 = 0x2f9e5cff;

enum Line {
    Me(String),
    Bot(String),
    /// An action that ran (or was cancelled): the assistant's own record of what it did.
    Log(String),
    Err(String),
}

struct Waiting {
    call: Call,
    action: Action,
}

struct Chat {
    input: Entity<InputState>,
    lines: Vec<Line>,
    turns: Vec<Turn>,
    cfg: Config,
    busy: bool,
    rounds: u8,
    /// Calls of the model's last answer not yet answered, and the answers so far.
    queue: Vec<Call>,
    results: Vec<(Call, String)>,
    /// The call waiting for the user's Apply / Cancel.
    waiting: Option<Waiting>,
    scroll: ScrollHandle,
    _sub: Subscription,
}

pub fn open(cx: &mut App) {
    let bounds = match cx.primary_display().map(|d| d.bounds()) {
        Some(b) => Bounds::new(point(b.origin.x + b.size.width - px(W) - px(14.), b.origin.y + (b.size.height - px(H)) / 2.), size(px(W), px(H))),
        None => Bounds::centered(None, size(px(W), px(H)), cx),
    };
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: None,
        focus: true,
        show: true,
        kind: WindowKind::Normal,
        is_movable: true,
        is_resizable: false,
        is_minimizable: false,
        window_background: WindowBackgroundAppearance::Transparent,
        ..Default::default()
    };
    let handle = match cx.open_window(options, |window, cx| cx.new(|cx| Chat::new(window, cx))) {
        Ok(h) => h,
        Err(e) => {
            log::warn!("assistant: the window did not open: {e:#}");
            cx.quit();
            return;
        }
    };
    // closing the window ends the process
    cx.on_window_closed(|cx, _| cx.quit()).detach();
    // a second launch only sets the flag: this loop brings the window forward
    cx.spawn(async move |cx| {
        loop {
            cx.background_executor().timer(Duration::from_millis(300)).await;
            if FOCUS.swap(false, Ordering::SeqCst) {
                let _ = cx.update(|cx| {
                    let _ = handle.update(cx, |_, window, _| window.activate_window());
                });
            }
        }
    })
    .detach();
}

impl Chat {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let cfg = Config::load();
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(crate::t!("Bir şey yaz…").to_string()));
        let sub = cx.subscribe_in(&input, window, |this, input, ev: &InputEvent, window, cx| {
            if let InputEvent::PressEnter { .. } = ev {
                let text = input.read(cx).value().to_string();
                if !text.trim().is_empty() && !this.busy && this.waiting.is_none() {
                    input.update(cx, |s, cx| s.set_value("", window, cx));
                    this.send(text.trim().to_string(), cx);
                }
            }
        });
        input.update(cx, |s, cx| s.focus(window, cx));
        let mut lines = Vec::new();
        if !cfg.enabled {
            lines.push(Line::Err(crate::t!("Asistan kapalı. Rufy Ayarlar > Asistan bölümünden aç.").to_string()));
        } else if !cfg.has_key() {
            lines.push(Line::Err(crate::t!("API anahtarı yok. Rufy Ayarlar > Asistan bölümünden ekle.").to_string()));
        } else {
            lines.push(Line::Bot(crate::t!("Merhaba! Windows ve Rufy ayarları için ne yapayım?").to_string()));
        }
        Self { input, lines, turns: Vec::new(), cfg, busy: false, rounds: 0, queue: Vec::new(), results: Vec::new(), waiting: None, scroll: ScrollHandle::new(), _sub: sub }
    }

    fn ready(&self) -> bool {
        self.cfg.enabled && self.cfg.has_key()
    }

    fn push(&mut self, l: Line, cx: &mut Context<Self>) {
        self.lines.push(l);
        // (the offset is clamped by the list: this puts the newest line in view)
        self.scroll.set_offset(point(px(0.), px(-1_000_000.)));
        cx.notify();
    }

    fn send(&mut self, text: String, cx: &mut Context<Self>) {
        self.push(Line::Me(text.clone()), cx);
        if !self.ready() {
            self.push(Line::Err(crate::t!("Asistan hazır değil: Ayarlar > Asistan.").to_string()), cx);
            return;
        }
        self.turns.push(Turn::User(text));
        self.rounds = 0;
        self.ask_model(cx);
    }

    /// Sends the conversation to the model on a background executor and handles the answer when it comes.
    fn ask_model(&mut self, cx: &mut Context<Self>) {
        self.busy = true;
        cx.notify();
        let cfg = self.cfg.clone();
        let turns = self.turns.clone();
        cx.spawn(async move |this, cx| {
            let answer = cx
                .background_executor()
                .spawn(async move {
                    let key = cfg.key().ok_or_else(|| "no API key".to_string())?;
                    provider::ask(&cfg, &key, &turns, &tools::declarations())
                })
                .await;
            let _ = this.update(cx, |this, cx| this.got(answer, cx));
        })
        .detach();
    }

    fn got(&mut self, answer: Result<Reply, String>, cx: &mut Context<Self>) {
        match answer {
            Err(e) => {
                self.busy = false;
                self.push(Line::Err(e), cx);
            }
            Ok(reply) => {
                if !reply.text.trim().is_empty() {
                    self.push(Line::Bot(reply.text.trim().to_string()), cx);
                }
                self.queue = reply.calls.clone();
                self.queue.reverse(); // (popped from the end, so the first call goes first)
                self.results.clear();
                self.turns.push(Turn::Model(reply));
                self.next_call(cx);
            }
        }
    }

    /// Takes the next call of the model's answer: a look runs now, a change waits for the user, a refused one is answered at once.
    fn next_call(&mut self, cx: &mut Context<Self>) {
        let Some(call) = self.queue.pop() else {
            // all answered: the results go back to the model, or the turn ends when it asked for nothing
            if self.results.is_empty() {
                self.busy = false;
                cx.notify();
            } else if self.rounds >= MAX_ROUNDS {
                self.busy = false;
                self.results.clear();
                self.push(Line::Err(crate::t!("Çok fazla adım: durdum.").to_string()), cx);
            } else {
                self.rounds += 1;
                let results = std::mem::take(&mut self.results);
                self.turns.push(Turn::Tool(results));
                self.ask_model(cx);
            }
            return;
        };
        match tools::validate(&call.name, &call.args) {
            Err(why) => {
                self.push(Line::Err(format!("{}: {why}", call.name)), cx);
                self.results.push((call, format!("refused: {why}")));
                self.next_call(cx);
            }
            Ok(action) if !action.needs_confirm() => self.run(call, action, cx),
            Ok(action) => {
                self.busy = false;
                self.waiting = Some(Waiting { call, action });
                cx.notify();
            }
        }
    }

    fn run(&mut self, call: Call, action: Action, cx: &mut Context<Self>) {
        self.busy = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let a = action.clone();
            let out = cx.background_executor().spawn(async move { tools::run(&a) }).await;
            let _ = this.update(cx, |this, cx| {
                if action.needs_confirm() {
                    this.push(Line::Log(format!("{}: {out}", action.describe())), cx);
                }
                this.results.push((call, out));
                this.next_call(cx);
            });
        })
        .detach();
    }

    fn apply(&mut self, cx: &mut Context<Self>) {
        if let Some(w) = self.waiting.take() {
            self.run(w.call, w.action, cx);
        }
    }

    fn cancel(&mut self, cx: &mut Context<Self>) {
        if let Some(w) = self.waiting.take() {
            self.push(Line::Log(format!("{}: {}", w.action.describe(), crate::t!("iptal"))), cx);
            self.results.push((w.call, "cancelled by the user".into()));
            self.busy = true;
            self.next_call(cx);
        }
    }
}

fn bubble(l: &Line) -> Div {
    let (bg, fg, right) = match l {
        Line::Me(_) => (BUBBLE_ME, TEXT, true),
        Line::Bot(_) => (BUBBLE_BOT, TEXT, false),
        Line::Log(_) => (LOG, DIM, false),
        Line::Err(_) => (LOG, ERR, false),
    };
    let t = match l {
        Line::Me(t) | Line::Bot(t) | Line::Log(t) | Line::Err(t) => t.clone(),
    };
    let row = div().w_full().flex().when(right, |d| d.justify_end());
    row.child(div().max_w(px(300.)).px_3().py_2().rounded(px(14.)).bg(rgba(bg)).text_color(rgba(fg)).text_size(px(13.)).child(t))
}

fn pill(id: &'static str, label: String, bg: u32) -> Stateful<Div> {
    div().id(id).px_4().py_1().rounded(px(10.)).bg(rgba(bg)).text_color(rgba(TEXT)).text_size(px(13.)).cursor_pointer().hover(|s| s.opacity(0.85)).child(label)
}

impl Render for Chat {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut list = v_flex().id("assistant-lines").flex_1().gap_2().px_3().py_2().overflow_y_scroll().track_scroll(&self.scroll);
        for l in &self.lines {
            list = list.child(bubble(l));
        }
        if self.busy {
            list = list.child(div().text_size(px(12.)).text_color(rgba(DIM)).child("…"));
        }
        if let Some(w) = &self.waiting {
            let card = v_flex()
                .gap_2()
                .p_3()
                .rounded(px(14.))
                .bg(rgba(0xffffff1f))
                .border_1()
                .border_color(rgba(EDGE))
                .child(div().text_size(px(12.)).text_color(rgba(DIM)).child(crate::t!("Onay gerekiyor").to_string()))
                .child(div().text_size(px(13.)).text_color(rgba(TEXT)).child(w.action.describe()))
                .child(
                    h_flex()
                        .gap_2()
                        .child(pill("assistant-apply", crate::t!("Uygula").to_string(), GREEN).on_click(cx.listener(|this, _, _, cx| this.apply(cx))))
                        .child(pill("assistant-cancel", crate::t!("İptal").to_string(), 0xffffff26).on_click(cx.listener(|this, _, _, cx| this.cancel(cx)))),
                );
            list = list.child(card);
        }

        let header = h_flex()
            .window_control_area(WindowControlArea::Drag)
            .w_full()
            .h(px(44.))
            .px_4()
            .items_center()
            .justify_between()
            .child(div().text_size(px(14.)).text_color(rgba(TEXT)).child(crate::t!("Windows Asistanı").to_string()))
            .child(
                div()
                    .id("assistant-close")
                    .occlude()
                    .size(px(26.))
                    .rounded(px(13.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .hover(|s| s.bg(rgba(0xffffff26)))
                    .on_click(|_, window, _| window.remove_window())
                    .child(Icon::new(gpui_kit::assets::IconName::X).size(px(14.)).text_color(rgba(DIM))),
            );

        let field = div().mx_3().mb_3().h(px(40.)).px_3().flex().items_center().rounded(px(20.)).bg(rgba(0xffffff1a)).child(crate::text_menu::input(&self.input).appearance(false));

        // the transparent window shows through the translucent fill: the "glass"
        div().size_full().p(px(1.)).child(v_flex().size_full().rounded(px(22.)).bg(rgba(CARD)).border_1().border_color(rgba(EDGE)).overflow_hidden().child(header).child(list).child(field))
    }
}
