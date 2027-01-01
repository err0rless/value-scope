//! Keys, the account, limits, and what is kept where. Also the questions that need an
//! answer before something is switched or taken away.

use eframe::egui::{
    Align2, Color32, Context, CornerRadius, CursorIcon, Id, Key, Layout, Pos2, Rect, Response,
    Sense, Stroke, Ui, UiBuilder, WidgetInfo, WidgetType, pos2, text_edit::TextEditState, vec2,
};
use vs_core::{
    AiSettings, AiTool, Command, Currency, Limits, Link, Money, Origin, Secret, Source, Store,
    Tone, TradeMode,
};

use super::rules::{point, well};
use super::ticket::{Note, head, note};
use super::{Act, Cx, Dialog, Page};
use crate::format;
use crate::theme;

use crate::ui::icons::{Icon, paint_icon};
use crate::ui::inside;
use crate::ui::page::{self, GAP, INSET};
use crate::ui::sheet::{self, Sheet};
use crate::ui::text;
use crate::ui::widgets::{Button, Emphasis, Field, Touch, focus_ring, slide_to_confirm, switch};

const TOSS_GUIDE: &str = "https://developers.tossinvest.com";
const DART_GUIDE: &str = "https://opendart.fss.or.kr/uss/umt/EgovMberInsertView.do";
const CLAUDE_GUIDE: &str = "https://code.claude.com/docs/en/setup";
const CODEX_GUIDE: &str = "https://developers.openai.com/codex/cli";

#[derive(Default)]
pub(super) struct State {
    toss_id: String,
    toss_secret: String,
    dart: String,
    contact: String,
    limits: Option<LimitFields>,
}

/// What the user has typed for the limits, and which ones it started from.
struct LimitFields {
    from: Limits,
    per_order: String,
    per_day: String,
    orders: String,
}

impl LimitFields {
    fn new(limits: &Limits) -> Self {
        Self {
            from: limits.clone(),
            per_order: format::price(Currency::Krw, limits.per_order),
            per_day: format::price(Currency::Krw, limits.per_day),
            orders: limits.orders_per_day.to_string(),
        }
    }

    fn limits(&self) -> Option<Limits> {
        Some(Limits {
            per_order: format::parse(&self.per_order)?,
            per_day: format::parse(&self.per_day)?,
            orders_per_day: self.orders.trim().parse().ok()?,
        })
    }
}

/// Takes a secret out of its field. Nothing of it stays in the field or in what egui keeps
/// for undoing.
fn take_secret(ctx: &Context, id: Id, text: &mut String) -> Secret {
    TextEditState::default().store(ctx, id);
    let typed = std::mem::take(text);
    let secret = Secret(typed.trim().to_owned());
    let mut bytes = typed.into_bytes();
    bytes.fill(0);
    std::hint::black_box(&bytes);
    secret
}

pub(super) fn show(ui: &mut Ui, cx: &mut Cx, state: &mut State, window: Rect) {
    let area = window.shrink2(vec2(page::EDGE, 0.0));
    page::scroll(ui, "settings", area, page::centered(area, 1180.0), |ui| {
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 46.0), Sense::hover());
        let at = pos2(rect.left() + 4.0, rect.center().y);
        let font = theme::semibold(26.0);
        text::paint(ui, at, Align2::LEFT_CENTER, "설정", font, theme::TEXT);
        let half = ((ui.available_width() - GAP) / 2.0).floor();
        page::columns(ui, &[half, half], |columns| {
            let [left, right] = columns else { return };
            toss(left, cx, state);
            dart(left, cx, state);
            sec(left, cx, state);
            assistant(left, cx);
            limits(right, cx, state);
            paper(right, cx);
            storage(right, cx.store);
        });
    });
}

/// A tray with its contents between the insets.
pub(super) fn section(
    ui: &mut Ui,
    title: &str,
    controls: impl FnOnce(&mut Ui),
    add: impl FnOnce(&mut Ui),
) {
    page::tray(ui, 0.0, |ui| {
        page::heading(ui, title, false, controls);
        let inner = ui.available_rect_before_wrap().shrink2(vec2(INSET, 0.0));
        let builder = UiBuilder::new().id_salt(title).max_rect(inner);
        ui.scope_builder(builder, |ui| {
            ui.spacing_mut().item_spacing = vec2(8.0, 10.0);
            add(ui);
        });
        ui.add_space(INSET);
    });
}

/// A dot that is full once a connection works. Only a failure has a color.
fn paint_link(ui: &Ui, at: Pos2, link: &Link, color: Color32) {
    match link {
        Link::Missing | Link::Connecting => {
            let line = Stroke::new(1.5, color);
            ui.painter().circle_stroke(at, 3.5, line);
        }
        Link::Connected | Link::Failed(_) => {
            ui.painter().circle_filled(at, 4.0, color);
        }
    }
}

/// A dot and a word about a connection.
pub(super) fn link_state(ui: &mut Ui, link: &Link) {
    let (word, color) = match link {
        Link::Missing => ("연결 전", theme::QUIET),
        Link::Connecting => ("연결하는 중", theme::MUTED),
        Link::Connected => ("연결됨", theme::TEXT),
        Link::Failed(_) => ("연결 안 됨", theme::CAUTION),
    };
    page::end_with_words(ui);
    let galley = text::line(ui, word, theme::semibold(13.0));
    let size = vec2(galley.size().x + 15.0, 24.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, word));
    let at = pos2(rect.left() + 4.0, rect.center().y);
    paint_link(ui, at, link, color);
    let at = pos2(rect.left() + 15.0, rect.center().y);
    text::put(ui.painter(), at, Align2::LEFT_CENTER, galley, color);
}

/// The name of a field above it.
fn labeled(ui: &mut Ui, id: Id, label: &str, field: Field, text: &mut String) -> bool {
    let size = vec2(ui.available_width(), 20.0 + field.height);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let at = pos2(rect.left() + 2.0, rect.top() + 7.0);
    let font = theme::regular(12.5);
    text::paint(ui, at, Align2::LEFT_CENTER, label, font, theme::MUTED);
    let place = rect.with_min_y(rect.top() + 20.0);
    let response = field.put(ui, id, place, text);
    response.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter))
}

fn toss(ui: &mut Ui, cx: &mut Cx, state: &mut State) {
    let store = cx.store;
    let link = store.link(Source::Toss);
    section(
        ui,
        "토스증권",
        |ui| link_state(ui, link),
        |ui| {
            if let Link::Failed(why) = link {
                note(ui, why, Note::Problem);
            }
            match link {
                Link::Connected | Link::Connecting => toss_account(ui, cx),
                Link::Missing | Link::Failed(_) => toss_keys(ui, cx, state),
            }
            if matches!(link, Link::Connected | Link::Failed(_)) {
                ui.horizontal(|ui| {
                    let again = Button::new("다시 연결").icon(Icon::Refresh);
                    if again.show(ui).clicked() {
                        cx.send(Command::Reconnect);
                    }
                    if forget_button(ui, "토스증권 키 삭제") {
                        cx.act(Act::Ask(Dialog::ForgetToss));
                    }
                });
            }
        },
    );
}

fn toss_keys(ui: &mut Ui, cx: &mut Cx, state: &mut State) {
    let text = "토스증권 PC(WTS)의 설정 › Open API에서 키를 발급받아 넣으면 내 계좌와 실시간 시세가 보입니다. 같은 화면의 '허용 IP'에 이 컴퓨터의 공인 IP도 등록해야 합니다.";
    text::paragraph(ui, text, 13.5, theme::MUTED);
    let (id_field, secret_field) = (Id::new("toss id"), Id::new("toss secret"));
    let width = ui.available_width();
    let secret = |name| Field {
        is_secret: true,
        hint: "붙여 넣기",
        ..Field::new(name, width)
    };
    let mut is_entered = labeled(
        ui,
        id_field,
        "client_id",
        secret("토스증권 client_id"),
        &mut state.toss_id,
    );
    is_entered |= labeled(
        ui,
        secret_field,
        "client_secret",
        secret("토스증권 client_secret"),
        &mut state.toss_secret,
    );
    let is_ready = !state.toss_id.trim().is_empty() && !state.toss_secret.trim().is_empty();
    ui.horizontal(|ui| {
        let connect = Button::new("연결")
            .named("토스증권 연결")
            .emphasis(Emphasis::Primary)
            .enabled(is_ready)
            .width(110.0);
        let is_clicked = connect.show(ui).clicked();
        if is_ready && (is_clicked || is_entered) {
            let ctx = ui.ctx().clone();
            let id = take_secret(&ctx, id_field, &mut state.toss_id);
            let secret = take_secret(&ctx, secret_field, &mut state.toss_secret);
            cx.send(Command::SaveTossKeys { id, secret });
        }
        web_button(ui, cx, "Open API 안내", TOSS_GUIDE);
    });
}

/// Leads to the question whether a key shall be deleted.
fn forget_button(ui: &mut Ui, name: &str) -> bool {
    let button = Button::new("키 삭제").named(name).icon(Icon::Trash);
    button.show(ui).clicked()
}

fn web_button(ui: &mut Ui, cx: &mut Cx, text: &str, address: &str) {
    let button = Button::new(text).icon(Icon::Out).emphasis(Emphasis::Quiet);
    let response = button.show(ui).on_hover_text(address);
    if response.clicked() {
        cx.act(Act::Browse(address.into()));
    }
}

/// Which account is used, as there may be several.
fn toss_account(ui: &mut Ui, cx: &mut Cx) {
    let store = cx.store;
    if store.accounts.is_empty() {
        text::paragraph(ui, "계좌를 불러오고 있습니다.", 13.5, theme::MUTED);
        return;
    }
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = 4.0;
        for account in &store.accounts {
            let is_chosen = store.account == Some(account.id);
            let name = format!("{} {}", account.kind, account.label);
            if radio(ui, &name, is_chosen, |_, _, _| {}).clicked() && !is_chosen {
                cx.send(Command::SelectAccount(account.id));
            }
        }
    });
}

/// One of several exclusive choices below each other. `add` paints more into its line and
/// gets the end of the name.
fn radio(
    ui: &mut Ui,
    name: &str,
    is_chosen: bool,
    add: impl FnOnce(&mut Ui, Rect, f32),
) -> Response {
    let size = vec2(ui.available_width(), 42.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    response.widget_info(|| WidgetInfo::selected(WidgetType::RadioButton, true, is_chosen, name));
    let touch = Touch::of(ui, &response);
    let round = CornerRadius::from(theme::RADIUS + 1.0);
    let fill = if is_chosen { theme::WELL } else { touch.fill() };
    ui.painter().rect_filled(rect, round, fill);
    let at = pos2(rect.left() + 21.0, rect.center().y);
    if is_chosen {
        ui.painter().circle_filled(at, 9.0, theme::KNOB);
        paint_icon(ui.painter(), at, 11.0, Icon::Check, theme::ON_ACCENT);
    } else {
        let line = Stroke::new(1.5, theme::FAINT);
        ui.painter().circle_stroke(at, 8.0, line);
    }
    let at = pos2(rect.left() + 42.0, rect.center().y);
    let font = theme::semibold(14.0);
    let name = text::paint_number(ui, at, Align2::LEFT_CENTER, name, font, theme::TEXT);
    add(ui, rect, name.right());
    focus_ring(ui, &response, rect, theme::RADIUS);
    response.on_hover_cursor(CursorIcon::PointingHand)
}

fn dart(ui: &mut Ui, cx: &mut Cx, state: &mut State) {
    let link = cx.store.link(Source::Dart);
    section(
        ui,
        "OpenDART · 국내 공시와 재무제표",
        |ui| link_state(ui, link),
        |ui| {
            if let Link::Failed(why) = link {
                note(ui, why, Note::Problem);
            }
            if matches!(link, Link::Connected | Link::Connecting) {
                text::paragraph(
                    ui,
                    "국내 기업의 공시와 재무제표를 받고 있습니다.",
                    13.5,
                    theme::MUTED,
                );
                if forget_button(ui, "OpenDART 키 삭제") {
                    cx.act(Act::Ask(Dialog::ForgetDart));
                }
                return;
            }
            let text =
                "금융감독원이 무료로 주는 인증키를 넣으면 국내 종목의 공시와 지표가 보입니다.";
            text::paragraph(ui, text, 13.5, theme::MUTED);
            let id = Id::new("dart key");
            let field = Field {
                is_secret: true,
                hint: "40자리 인증키 붙여 넣기",
                ..Field::new("OpenDART 인증키", ui.available_width())
            };
            let is_entered = labeled(ui, id, "인증키", field, &mut state.dart);
            let is_ready = !state.dart.trim().is_empty();
            ui.horizontal(|ui| {
                let save = Button::new("저장")
                    .named("OpenDART 키 저장")
                    .emphasis(Emphasis::Primary)
                    .enabled(is_ready)
                    .width(110.0);
                let is_clicked = save.show(ui).clicked();
                if is_ready && (is_clicked || is_entered) {
                    let key = take_secret(ui.ctx(), id, &mut state.dart);
                    cx.send(Command::SaveDartKey(key));
                }
                web_button(ui, cx, "인증키 신청", DART_GUIDE);
            });
        },
    );
}

fn sec(ui: &mut Ui, cx: &mut Cx, state: &mut State) {
    let link = cx.store.link(Source::Sec);
    section(
        ui,
        "SEC EDGAR · 미국 공시와 재무제표",
        |ui| link_state(ui, link),
        |ui| {
            if let Link::Failed(why) = link {
                note(ui, why, Note::Problem);
            }
            let text = "키 없이 쓸 수 있습니다. 다만 SEC는 요청에 연락처를 적어 달라고 하며, 없으면 일부 요청을 거절합니다. 적은 이메일은 SEC에만 보냅니다.";
            text::paragraph(ui, text, 13.5, theme::MUTED);
            let id = Id::new("sec contact");
            let field = Field {
                hint: "선택 사항",
                ..Field::new("SEC에 보낼 이메일", ui.available_width())
            };
            let is_entered = labeled(ui, id, "연락처 이메일", field, &mut state.contact);
            let contact = state.contact.trim();
            let is_ready = contact.is_empty() || contact.contains('@');
            let save = Button::new("저장").named("SEC 연락처 저장").width(110.0);
            let is_clicked = save.enabled(is_ready).show(ui).clicked();
            if is_ready && (is_clicked || is_entered) {
                cx.send(Command::SetSecContact(contact.to_owned()));
                let title = if contact.is_empty() {
                    "SEC 연락처를 지웠습니다"
                } else {
                    "SEC 연락처를 저장했습니다"
                };
                cx.act(Act::Tell(Tone::Done, title.into(), String::new()));
            }
        },
    );
}

/// Which tool answers questions, if any. The user signs in there and never here.
fn assistant(ui: &mut Ui, cx: &mut Cx) {
    let store = cx.store;
    section(
        ui,
        "AI 도우미",
        |_| {},
        |ui| {
            let text = "회사를 정리하고, 공시를 한국어로 요약하고, 내 종목의 뉴스를 브리핑하고, 질문에 답합니다. 글만 쓰며 주문하거나 규칙을 만들지 못합니다.";
            text::paragraph(ui, text, 13.5, theme::MUTED);
            ui.scope(|ui| {
                ui.spacing_mut().item_spacing.y = 4.0;
                let tools = AiTool::ALL.map(Some);
                for tool in [None].into_iter().chain(tools) {
                    tool_row(ui, cx, tool);
                }
            });
            let text = "API 키 없이, 이 컴퓨터에 설치된 Claude Code나 Codex에 로그인해 둔 구독을 씁니다. 앱은 그 로그인 정보를 읽거나 저장하지 않습니다.";
            text::paragraph(ui, text, 13.0, theme::QUIET);
            if let Some(tool) = store.ai.tool {
                tool_problem(ui, cx, tool);
                ui.add_space(2.0);
                private_amounts(ui, cx);
            }
        },
    );
}

fn tool_row(ui: &mut Ui, cx: &mut Cx, tool: Option<AiTool>) {
    let store = cx.store;
    let is_chosen = store.ai.tool == tool;
    let (name, about) = match tool {
        None => ("사용 안 함", ""),
        Some(AiTool::Claude) => ("Claude", "Claude 구독으로"),
        Some(AiTool::Codex) => ("Codex", "ChatGPT 구독으로"),
    };
    let link = tool.and_then(|tool| store.ai_links.get(&tool));
    let state = link.map(|link| match link {
        Link::Missing => ("설치되지 않음", theme::MUTED, link),
        Link::Connecting => ("확인하는 중", theme::MUTED, link),
        Link::Connected => ("사용 가능", theme::TEXT, link),
        Link::Failed(_) => ("확인 필요", theme::CAUTION, link),
    });
    let response = radio(ui, name, is_chosen, |ui, rect, end| {
        if !about.is_empty() {
            let at = pos2(end + 8.0, rect.center().y);
            let font = theme::regular(12.5);
            text::paint(ui, at, Align2::LEFT_CENTER, about, font, theme::MUTED);
        }
        if let Some((word, color, link)) = state {
            let at = rect.right_center() - vec2(14.0, 0.0);
            let font = theme::semibold(12.5);
            let word = text::paint(ui, at, Align2::RIGHT_CENTER, word, font, color);
            let at = pos2(word.left() - 10.0, rect.center().y);
            paint_link(ui, at, link, color);
        }
    });
    if response.clicked() && !is_chosen {
        cx.send(Command::SetAi(AiSettings { tool, ..store.ai }));
    }
}

/// Why the chosen tool can't answer, and what the user can do about it.
fn tool_problem(ui: &mut Ui, cx: &mut Cx, tool: AiTool) {
    let (why, is_missing) = match cx.store.ai_links.get(&tool) {
        Some(Link::Missing) => {
            let (program, command) = match tool {
                AiTool::Claude => ("Claude Code", "claude auth login"),
                AiTool::Codex => ("Codex CLI", "codex login"),
            };
            let text = format!(
                "{program}가 설치되어 있지 않습니다. 설치한 뒤 터미널에서 {command}으로 로그인하고 다시 확인해 주세요."
            );
            (text, true)
        }
        Some(Link::Failed(why)) => (why.clone(), false),
        Some(Link::Connecting | Link::Connected) | None => return,
    };
    note(ui, &why, Note::Problem);
    ui.horizontal(|ui| {
        // The engine looks at both tools again whenever the settings arrive.
        let again = Button::new("다시 확인").named("AI 도구 다시 확인");
        if again.icon(Icon::Refresh).show(ui).clicked() {
            cx.send(Command::SetAi(cx.store.ai));
        }
        if is_missing {
            let guide = match tool {
                AiTool::Claude => CLAUDE_GUIDE,
                AiTool::Codex => CODEX_GUIDE,
            };
            web_button(ui, cx, "설치 안내", guide);
        }
    });
}

/// The one thing that is only sent if the user wants that.
fn private_amounts(ui: &mut Ui, cx: &mut Cx) {
    let mut settings = cx.store.ai;
    let about =
        "질문과 브리핑에 내 보유 수량, 평가 금액, 손익을 함께 보냅니다. 끄면 종목 이름만 보냅니다.";
    let width = ui.available_width();
    let words = text::wrapped(ui, about, theme::regular(13.0), width - 62.0, 4);
    let size = vec2(width, (24.0 + words.size().y).max(44.0));
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let at = pos2(rect.left(), rect.top() + 10.0);
    let font = theme::semibold(14.0);
    let label = "보유 수량·금액도 보내기";
    text::paint(ui, at, Align2::LEFT_CENTER, label, font, theme::TEXT);
    let at = pos2(rect.left(), rect.top() + 24.0);
    ui.painter().galley(at, words, theme::MUTED);
    let place = Rect::from_min_size(pos2(rect.right() - 46.0, rect.top()), vec2(46.0, 26.0));
    let is_changed = inside(ui, "amounts", place, Layout::default(), |ui| {
        switch(ui, &mut settings.shares_amounts, label).changed()
    });
    if is_changed {
        cx.send(Command::SetAi(settings));
    }
}

fn limits(ui: &mut Ui, cx: &mut Cx, state: &mut State) {
    let known = &cx.store.limits;
    if state.limits.as_ref().is_none_or(|f| f.from != *known) {
        state.limits = Some(LimitFields::new(known));
    }
    let Some(fields) = &mut state.limits else {
        return;
    };
    section(
        ui,
        "실거래 한도",
        |_| {},
        |ui| {
            let text = "실제 돈으로 나가는 모든 주문에 적용됩니다. 자동매매 규칙이 내는 주문도 같습니다. 달러 주문은 환율로 바꿔 계산합니다.";
            text::paragraph(ui, text, 13.5, theme::MUTED);
            let width = ui.available_width();
            let number = |name, unit| Field {
                is_number: true,
                unit,
                ..Field::new(name, width)
            };
            let id = Id::new("limits");
            let first = number("주문 한 건의 한도", "원");
            labeled(ui, id.with(0), "주문 한 건", first, &mut fields.per_order);
            let second = number("하루 매수 한도", "원");
            labeled(
                ui,
                id.with(1),
                "하루 매수 합계",
                second,
                &mut fields.per_day,
            );
            let third = number("하루 주문 횟수", "회");
            labeled(ui, id.with(2), "하루 주문 횟수", third, &mut fields.orders);
            let typed = fields.limits();
            let is_new = typed.as_ref().is_some_and(|typed| *typed != fields.from);
            let save = Button::new("한도 저장")
                .emphasis(Emphasis::Primary)
                .enabled(is_new)
                .width(110.0);
            if let (true, Some(typed)) = (save.show(ui).clicked(), typed) {
                cx.send(Command::SetLimits(typed));
            }
        },
    );
}

fn paper(ui: &mut Ui, cx: &mut Cx) {
    let store = cx.store;
    section(
        ui,
        "모의투자",
        |_| {},
        |ui| {
            let text = "가상의 돈으로 주문과 규칙을 연습합니다. 어떤 주문도 이 컴퓨터를 떠나지 않습니다. 앱은 언제나 모의투자로 시작합니다.";
            text::paragraph(ui, text, 13.5, theme::MUTED);
            if let Some(p) = &store.paper_portfolio {
                let total = Money {
                    krw: p.value.krw.saturating_add(p.cash.krw),
                    usd: p.value.usd.saturating_add(p.cash.usd),
                };
                let won = super::home::in_krw(p, total);
                let value = won.map_or(format::UNKNOWN.into(), |won| {
                    format::sum(Currency::Krw, won.round())
                });
                let name = match p.origin {
                    Origin::Sample => "가상 자산 (예시)",
                    Origin::Live => "가상 자산",
                };
                page::fact(ui, name, &value, theme::TEXT);
            }
            let reset = Button::new("모의투자 처음부터").icon(Icon::Refresh);
            if reset.show(ui).clicked() {
                cx.act(Act::Ask(Dialog::ResetPaper));
            }
        },
    );
}

fn storage(ui: &mut Ui, store: &Store) {
    section(
        ui,
        "무엇을 어디에 저장하나",
        |_| {},
        |ui| {
            ui.spacing_mut().item_spacing.y = 12.0;
            for (icon, title, text) in [
                (
                    Icon::Key,
                    "키",
                    "Windows 자격 증명 관리자에만 저장합니다. 파일이나 기록에는 남기지 않습니다.",
                ),
                (
                    Icon::Stock,
                    "관심 종목, 한도, 모의투자",
                    "이 컴퓨터의 %LOCALAPPDATA%\\value-scope 폴더에 저장합니다.",
                ),
                (
                    Icon::Report,
                    "공시와 재무제표",
                    "같은 폴더에 12시간 동안 보관해 다시 받지 않습니다.",
                ),
                (
                    Icon::Out,
                    "밖으로 나가는 것",
                    "시세와 주문은 토스증권, 공시는 DART와 SEC, 종목 뉴스는 Google 뉴스에 요청합니다. 그래서 Google은 어떤 종목 이름을 찾는지 알 수 있습니다. 개발자에게 보내는 것은 없습니다.",
                ),
            ] {
                stored(ui, icon, title, text);
            }
            if let Some(tool) = store.ai.tool {
                let amounts = match store.ai.shares_amounts {
                    true => ", 내 보유 수량과 금액",
                    false => "",
                };
                let company = match tool {
                    AiTool::Claude => "Anthropic",
                    AiTool::Codex => "OpenAI",
                };
                let text = format!(
                    "요청할 때마다 필요한 것만 {company}에 보냅니다: 종목 이름과 시세, 지표, 공시, 뉴스, 내 질문{amounts}. 계좌번호와 주문은 보내지 않습니다."
                );
                stored(ui, Icon::Sparkle, "AI가 읽는 것", &text);
            }
        },
    );
}

fn stored(ui: &mut Ui, icon: Icon, title: &str, text: &str) {
    const LEFT: f32 = 32.0;
    let width = ui.available_width();
    let words = text::wrapped(ui, text, theme::regular(13.0), width - LEFT, 8);
    let size = vec2(width, 22.0 + words.size().y);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let at = pos2(rect.left() + 9.0, rect.top() + 9.0);
    paint_icon(ui.painter(), at, 16.0, icon, theme::MUTED);
    let at = pos2(rect.left() + LEFT, rect.top() + 9.0);
    let font = theme::semibold(13.5);
    text::paint(ui, at, Align2::LEFT_CENTER, title, font, theme::TEXT);
    let at = pos2(rect.left() + LEFT, rect.top() + 21.0);
    ui.painter().galley(at, words, theme::MUTED);
}

// --- Questions ----------------------------------------------------------------

/// Returns whether the sheet stays.
pub(super) fn ask(
    ctx: &Context,
    cx: &mut Cx,
    dialog: &mut Dialog,
    is_new: bool,
    from: Option<Rect>,
) -> bool {
    let (name, width) = match dialog {
        Dialog::Mode => ("mode", 480.0),
        Dialog::ResumeRule { .. } => ("resume", 440.0),
        _ => ("question", 400.0),
    };
    let sheet = Sheet {
        width,
        from,
        is_new,
        keeps_input: false,
        top: None,
    };
    let shown = sheet::show(ctx, name, sheet, |ui| {
        ui.spacing_mut().item_spacing = vec2(8.0, 14.0);
        match dialog {
            Dialog::Mode => mode(ui, cx),
            Dialog::ResumeRule { id, text } => resume(ui, cx, id, text),
            Dialog::DeleteRule { id, name } => {
                let text =
                    format!("'{name}' 규칙과 그 기록을 삭제합니다. 이미 낸 주문은 그대로입니다.");
                let command = Command::DeleteRule(id.clone());
                let action = (Icon::Trash, "삭제");
                question(ui, cx, "규칙을 삭제할까요?", &text, action, command)
            }
            Dialog::ResetPaper => {
                let text = "모의투자의 보유 종목과 주문을 지우고 처음 금액으로 되돌립니다. 모의 규칙은 지우지 않고 모두 멈춥니다. 실제 계좌는 바뀌지 않습니다.";
                let command = Command::ResetPaper;
                let action = (Icon::Refresh, "처음부터");
                question(ui, cx, "모의투자를 처음부터 할까요?", text, action, command)
            }
            Dialog::ForgetToss => {
                let text = "이 컴퓨터에서 키를 지우고 예시 화면으로 돌아갑니다. 토스증권에 등록된 실거래 규칙과 주문은 계속되니, 필요하면 먼저 '모두 중지'를 누르세요.";
                let command = Command::DeleteTossKeys;
                let action = (Icon::Trash, "키 삭제");
                question(ui, cx, "토스증권 키를 삭제할까요?", text, action, command)
            }
            Dialog::ForgetDart => {
                let text =
                    "이 컴퓨터에서 키를 지웁니다. 국내 공시와 재무제표를 더는 받지 않습니다.";
                let command = Command::DeleteDartKey;
                let action = (Icon::Trash, "키 삭제");
                question(ui, cx, "OpenDART 키를 삭제할까요?", text, action, command)
            }
            Dialog::Ticket(_) | Dialog::Rule(_) => false,
        }
    });
    shown.inner && !shown.is_left
}

fn question(
    ui: &mut Ui,
    cx: &mut Cx,
    title: &str,
    text: &str,
    (icon, action): (Icon, &str),
    command: Command,
) -> bool {
    let mut stays = !head(ui, title);
    text::paragraph(ui, text, 14.0, theme::MUTED);
    let half = (ui.available_width() - 8.0) / 2.0;
    ui.horizontal(|ui| {
        stays &= !Button::new("취소").large().width(half).show(ui).clicked();
        let button = Button::new(action).icon(icon).large().width(half);
        if button.show(ui).clicked() {
            cx.send(command);
            stays = false;
        }
    });
    stays
}

fn resume(ui: &mut Ui, cx: &mut Cx, id: &str, text: &str) -> bool {
    let stays = !head(ui, "실거래 규칙을 다시 시작할까요?");
    well(ui, text, 15.0);
    let about = "앱을 닫아도 계속 실행되고, 조건이 맞으면 다시 묻지 않고 실제 돈으로 주문합니다.";
    point(ui, Icon::Bolt, about);
    if slide_to_confirm(ui, "밀어서 실거래 규칙 시작", ui.available_width(), true) {
        cx.send(Command::SetRuleActive(id.to_owned(), true));
        return false;
    }
    stays
}

/// Explains both kinds of money, and switches between them.
fn mode(ui: &mut Ui, cx: &mut Cx) -> bool {
    let store = cx.store;
    let is_live = store.mode == TradeMode::Live;
    let mut stays = !head(
        ui,
        if is_live {
            "지금은 실거래입니다"
        } else {
            "지금은 모의투자입니다"
        },
    );
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = 10.0;
        if is_live {
            point(ui, Icon::Warning, "주문을 확인하면 토스증권 계좌의 실제 돈으로 거래합니다.");
            point(ui, Icon::Refresh, "모의투자로 돌아가도 이미 낸 주문과 실거래 규칙은 남습니다.");
            point(ui, Icon::Stop, "'모두 중지'는 규칙을 멈추고 미체결 주문을 취소한 뒤 모의투자로 돌아갑니다.");
        } else {
            point(ui, Icon::Check, "가상의 돈으로 연습합니다. 어떤 주문도 토스증권에 가지 않습니다.");
            point(ui, Icon::Warning, "실거래를 켜면 확인한 주문이 내 계좌의 실제 돈으로 나갑니다.");
            let text = format!(
                "주문 한 건은 {}, 하루 매수는 {}, 하루 {}회까지로 제한합니다. 설정에서 바꿀 수 있습니다.",
                format::sum(Currency::Krw, store.limits.per_order),
                format::sum(Currency::Krw, store.limits.per_day),
                store.limits.orders_per_day
            );
            point(ui, Icon::Info, &text);
            point(ui, Icon::Refresh, "앱을 다시 켜면 언제나 모의투자로 시작합니다.");
            if store.has_live() {
                point(ui, Icon::Stop, "남아 있는 실주문과 실거래 규칙은 지금도 계속됩니다. '모두 중지'로 멈출 수 있습니다.");
            }
        }
    });
    if is_live {
        let button = Button::new("모의투자로 돌아가기")
            .emphasis(Emphasis::Primary)
            .large()
            .width(ui.available_width());
        if button.show(ui).clicked() {
            cx.send(Command::SetMode(TradeMode::Paper));
            return false;
        }
        return stays;
    }
    if let Some(why) = why_not_live(store) {
        note(ui, why, Note::Hint);
        let button = Button::new("설정에서 연결하기").icon(Icon::Key).large();
        if button.width(ui.available_width()).show(ui).clicked() {
            cx.act(Act::Go(Page::Settings));
            stays = false;
        }
        return stays;
    }
    if slide_to_confirm(ui, "밀어서 실거래 켜기", ui.available_width(), true) {
        cx.send(Command::SetMode(TradeMode::Live));
        return false;
    }
    stays
}

fn why_not_live(store: &Store) -> Option<&'static str> {
    match store.link(Source::Toss) {
        Link::Connected => None,
        Link::Connecting => Some("토스증권에 연결하고 있습니다. 연결되면 실거래를 켤 수 있습니다."),
        Link::Missing => Some("실거래를 켜려면 먼저 토스증권 키를 연결해야 합니다."),
        Link::Failed(_) => Some("토스증권에 연결되지 않아 실거래를 켤 수 없습니다."),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_secret_leaves_nothing_in_its_field() {
        let ctx = Context::default();
        let id = Id::new("secret");
        let mut text = " key ".to_owned();
        let secret = take_secret(&ctx, id, &mut text);
        assert_eq!(secret.0, "key");
        assert!(text.is_empty());
    }

    #[test]
    fn limits_need_numbers() {
        let mut fields = LimitFields::new(&Limits::default());
        assert_eq!(fields.limits(), Some(Limits::default()));
        fields.orders = "많이".into();
        assert_eq!(fields.limits(), None);
    }
}
