//! Chat with an AI endpoint from the bar: past chats down the left, the
//! conversation in the middle, and the composer at the bottom. Esc or the
//! close button hides the panel; the chats stay until they are deleted.
use super::home::ago;
use crate::state::*;
use crate::ui::*;
use smooth_core::i18n::tr;
use smooth_core::rect;

pub const W: f32 = 780.0;
const H: f32 = 560.0;
const PAD: f32 = 18.0;
const RAIL: f32 = 208.0;
const HEAD: f32 = 48.0;
const FOOT: f32 = 58.0;
const ROW: f32 = 46.0;

pub fn size(ctx: Ctx) -> (f32, f32) {
    (W.min(ctx.w - 24.0), H.min(ctx.h - 24.0))
}

/// Width of the transcript: the whole panel, less the rail when it shows.
fn transcript_w(st: &State) -> f32 {
    (W - if st.chat_history { RAIL } else { 0.0 } - PAD * 2.0 - 24.0).max(120.0)
}
/// Total height of the transcript, measured the way `body` paints it.
fn transcript_height(ui: &Ui, st: &State) -> f32 {
    let w = transcript_w(st);
    let mut h = 12.0;
    for m in st.chat().map_or(&[][..], |c| &c.messages[..]) {
        h += if m.role == "assistant" { super::markdown::layout(ui, &m.text, w).height() + 28.0 } else { ui.p.shared().measure(&m.text, 13.5, 400, Some(w)).1 + 28.0 };
    }
    if st.chat_busy {
        h += 40.0;
    }
    h
}

pub fn draw(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area().inset(PAD, PAD);

    // Header: what you are talking to, and the way out.
    let mut head = a.cut_top(HEAD);
    a.cut_top(10.0);
    ui.icon_button(head.cut_left(34.0).center(32.0, 32.0), if st.chat_history { g::RIGHT } else { g::LEFT }, tr("Chat history"), Act::ChatHistory);
    head.cut_left(6.0);
    ui.icon_button(head.cut_right(34.0).center(32.0, 32.0), g::CLOSE, tr("Hide chat"), Act::Close);
    head.cut_right(6.0);
    let (name, sub) = match st.chat_endpoint() {
        Some((p, m)) => (m.label(), format!("{} · {}", p.name, p.base_url)),
        None => (tr("No endpoint chosen").to_string(), tr("Choose one in Settings → Chat").to_string()),
    };
    ui.text(&name, rect(head.x, head.y + 4.0, head.w, 20.0), 14.0, 600, c.text);
    ui.text(&sub, rect(head.x, head.y + 24.0, head.w, 16.0), 11.5, 400, c.dim);
    if let Some(e) = &st.chat_error {
        // One line under the header, until the next message clears it.
        let mut note = a.cut_top(22.0);
        note.cut_left(4.0);
        ui.text(e, note, 12.0, 400, c.bad);
    }
    // The rail of past chats, only when its button has been clicked.
    if st.chat_history {
        let rail = a.cut_right(RAIL);
        a.cut_right(14.0);
        let mut r = rail;
        let mut head = r.cut_top(32.0);
        ui.text(tr("Chats"), rect(head.x, head.y + 2.0, head.w - 38.0, 20.0), 12.5, 600, c.dim);
        let add = head.cut_right(30.0).center(28.0, 28.0);
        ui.p.icon(g::ADD, add, 14.0, c.dim);
        let shown = (a.h / ROW).floor() as usize;
        ui.spot(add, tr("New chat"), 14.0, Act::ChatNew).tip = Some(tr("New chat").to_string());
        for chat in st.chats.list.iter().take(shown) {
            let row = r.cut_top(ROW);
            if Some(chat.id) == st.chat_active {
                ui.p.fill(row, 10.0, c.raised);
            }
            ui.spot(row, &chat.title, 10.0, Act::ChatOpen(chat.id));
            let q = row.inset(10.0, 0.0);
            ui.text(&chat.title, rect(q.x, q.y + 6.0, q.w, 18.0), 12.5, if Some(chat.id) == st.chat_active { 600 } else { 400 }, c.text);
            ui.text(&ago(st, chat.updated), rect(q.x, q.y + 24.0, q.w, 14.0), 11.0, 400, c.faint);
        }
        if st.chats.list.is_empty() {
            ui.text(tr("Nothing here yet"), rect(rail.x, rail.y + 8.0, rail.w, 18.0), 12.0, 400, c.faint);
        }
    }
    let mut foot = a.cut_bottom(FOOT);
    foot.cut_bottom(8.0);
    ui.field(rect(foot.x, foot.y, foot.w - 92.0, foot.h), Field::Chat, tr("Ask anything…"), Some(g::TEXT), 13.5);
    ui.button(rect(foot.right() - 84.0, foot.y, 84.0, foot.h), Some(g::RIGHT), tr("Send"), Kind::Primary, Act::Submit(Field::Chat));

    // The transcript scrolls; the rest stays put.
    match st.chat() {
        Some(chat) if !chat.messages.is_empty() => ui.out.body = Some((a, transcript_height(ui, st))),
        _ => ui.empty(a, g::TEXT, tr("Say hello"), tr("The first message starts a new chat")),
    }
}

pub fn body(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let Some(chat) = st.chat() else { return };
    let mut a = ui.p.area();
    a.cut_top(12.0);
    for (idx, m) in chat.messages.iter().enumerate() {
        let mine = m.role == "user";
        let w = transcript_w(st);
        let h = if mine { ui.p.shared().measure(&m.text, 13.5, 400, Some(w)).1 + 28.0 } else { super::markdown::layout(ui, &m.text, w).height() + 28.0 };
        let r = a.cut_top(h);
        let (bg, role) = if mine { (c.accent.alpha(0.16), tr("You")) } else { (c.card, chat.model.as_str()) };
        ui.p.fill(r.inset(2.0, 1.0), 12.0, bg);
        let mut q = r.inset(12.0, 6.0);
        ui.text(role, q.cut_top(16.0), 11.0, 600, c.dim);
        if mine {
            ui.para(&m.text, q, 13.5, c.text);
        } else {
            let layout = super::markdown::layout(ui, &m.text, w);
            super::markdown::draw(ui, &layout, q);
            let btn = q.cut_right(30.0).cut_top(20.0).inset(5.0, 0.0);
            ui.icon_button(btn, g::EDIT, tr("Open in editor"), Act::ChatSendToEditor(chat.id, idx));
        }
    }
    if st.chat_busy {
        ui.text(tr("Thinking…"), a.cut_top(40.0).inset(12.0, 0.0), 12.5, 400, c.dim);
    }
}
