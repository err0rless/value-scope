//! Keys, the account, light and dark, limits, and what is kept where. Also the questions that
//! need an answer before something is switched or taken away.

use eframe::egui::{
    Align2, Context, Id, Key, Layout, Rect, RectAlign, Response, Sense, Ui, WidgetInfo, WidgetType,
    pos2, text_edit::TextEditState, vec2,
};
use vs_core::{
    AiSettings, AiTool, Command, Currency, Language, Limits, Link, Origin, Phrase, Secret, Source,
    Store, Tone, TradeMode, phrase, tr, trf,
};

use super::{Act, Cx, Dialog, Page, ai, trade};
use crate::choices::Appearance;
use crate::format::{self, own};
use crate::theme;
use crate::ui::chrome;
use crate::ui::icons::{Icon, paint_icon};
use crate::ui::inside;
use crate::ui::menus;
use crate::ui::page::{self, Grid, Note, SECTION, note, point};
use crate::ui::sheet::{self, Sheet};
use crate::ui::text;
use crate::ui::widgets::{
    Button, Choice, Emphasis, Field, more, segmented, slide_to_confirm, switch,
};

const TOSS_GUIDE: &str = "https://developers.tossinvest.com";
const DART_GUIDE: &str = "https://opendart.fss.or.kr/uss/umt/EgovMberInsertView.do";
const TIINGO_GUIDE: &str = "https://www.tiingo.com/account/api/token";
const CLAUDE_GUIDE: &str = "https://code.claude.com/docs/en/setup";
const CLAUDE_PRIVACY: &str = "https://claude.ai/settings/data-privacy-controls";
const CHATGPT_PRIVACY: &str = "https://chatgpt.com/#settings/DataControls";
const CODEX_GUIDE: &str = "https://developers.openai.com/codex/cli";

#[derive(Default)]
pub(super) struct State {
    toss_id: String,
    toss_secret: String,
    dart: String,
    tiingo: String,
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

/// The connection that decides what all other pages show is large, and the rest stands below it
/// in three columns.
pub(super) fn show(ui: &mut Ui, cx: &mut Cx, state: &mut State, window: Rect) {
    page::scroll(ui, "settings", window, 0..3, |ui, grid| {
        page::columns(ui, grid, [2, 1], |[left, right]| {
            broker(left, grid, cx);
            match cx.store.link(Source::Toss) {
                Link::Connected | Link::Connecting => accounts(right, cx),
                Link::Missing | Link::Failed(_) => broker_keys(right, cx, state),
            }
        });
        ui.add_space(SECTION);
        page::columns(ui, grid, [1, 1, 1], |[first, second, third]| {
            screen(first, cx);
            language(first, cx);
            assistant(first, cx);
            dart(second, cx, state);
            sec(second, cx, state);
            if cx.trades {
                tiingo(second, cx, state);
                limits(third, cx, state);
                paper(third, cx);
            } else {
                tiingo(third, cx, state);
                left_over(third, cx);
            }
        });
        let button = more(
            ui,
            tr!("저장과 전송 안내", "Storage and privacy"),
            tr!("저장과 전송 안내", "Storage and privacy"),
        );
        if button.clicked() {
            cx.act(Act::Ask(Dialog::Storage));
        }
    });
}

/// Between the parts of a section.
const SPACING: eframe::egui::Vec2 = vec2(8.0, 12.0);

fn section(ui: &mut Ui, [title, about]: [&str; 2], link: Option<&Link>, add: impl FnOnce(&mut Ui)) {
    page::section_about(ui, title, about, false, |ui| {
        if let Some(link) = link {
            link_state(ui, link);
        }
    });
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing = SPACING;
        add(ui);
    });
    ui.add_space(SECTION);
}

/// How a connection is, as a sign and a word.
fn link_state(ui: &mut Ui, link: &Link) {
    const SIGN: f32 = 15.0;
    let (word, color) = match link {
        Link::Missing => (tr!("연결 전", "Not connected"), theme::muted()),
        Link::Connecting => (tr!("연결하는 중", "Connecting"), theme::muted()),
        Link::Connected => (tr!("연결됨", "Connected"), theme::text()),
        Link::Failed(_) => (tr!("연결 안 됨", "Failed"), theme::text()),
    };
    let galley = text::line(ui, word, theme::regular(14.0));
    let size = vec2(galley.size().x + SIGN, 24.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, word));
    chrome::paint_link(ui, rect.left_center() + vec2(4.0, 0.0), link);
    let at = rect.left_center() + vec2(SIGN, 0.0);
    text::put(ui.painter(), at, Align2::LEFT_CENTER, galley, color);
}

/// The name of a field above it. Returns whether the user wants to go on from there.
fn labeled(ui: &mut Ui, id: Id, label: &str, field: Field, text: &mut String) -> bool {
    const LABEL: f32 = 22.0;
    let size = vec2(ui.available_width(), LABEL + field.height);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let at = pos2(rect.left(), rect.top() + 8.0);
    let font = theme::regular(13.0);
    text::paint(ui, at, Align2::LEFT_CENTER, label, font, theme::muted());
    let place = rect.with_min_y(rect.top() + LABEL);
    let response = field.put(ui, id, place, text);
    response.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter))
}

const HOW_TO_GET_KEYS: Phrase = phrase(
    "토스증권 PC(WTS)의 설정 › Open API에서 키를 발급받아 넣으면 내 계좌와 실시간 시세가 보입니다. 같은 화면의 '허용 IP'에 이 컴퓨터의 공인 IP도 등록해야 합니다.",
    "In Toss Securities for PC (WTS), create keys under Settings › Open API and enter them here to see your account and live quotes. Add the public IP of this computer to the allowed IPs ('허용 IP') on the same page.",
);

/// How the connection to the broker is, and what can be done about it.
fn broker(ui: &mut Ui, grid: &Grid, cx: &mut Cx) {
    let link = cx.store.link(Source::Toss);
    let line = page::first_line(ui, grid);
    page::label(ui, line, tr!("토스증권", "Toss Securities"), "", false);
    let [title, words] = match link {
        Link::Missing => [
            tr!("지금은 예시 화면입니다", "These are samples"),
            HOW_TO_GET_KEYS.get(),
        ],
        Link::Connecting => [
            tr!(
                "토스증권에 연결하고 있습니다",
                "Connecting to Toss Securities"
            ),
            tr!(
                "계좌와 시세를 불러오고 있습니다.",
                "Loading your account and quotes."
            ),
        ],
        Link::Connected => [
            tr!("토스증권에 연결돼 있습니다", "Connected to Toss Securities"),
            tr!(
                "내 계좌와 실시간 시세를 받고 있습니다.",
                "Receiving your account and live quotes."
            ),
        ],
        Link::Failed(why) => [
            tr!(
                "토스증권에 연결하지 못했습니다",
                "Could not connect to Toss Securities"
            ),
            why,
        ],
    };
    page::statement(ui, grid, title, words);
    if matches!(link, Link::Connected | Link::Failed(_)) {
        ui.add_space(18.0);
        ui.horizontal(|ui| {
            let again = Button::new(tr!("다시 연결", "Reconnect")).icon(Icon::Refresh);
            if again.show(ui).clicked() {
                cx.send(Command::Reconnect);
            }
            if forget_button(ui, tr!("토스증권 키 삭제", "Delete Toss Securities keys")) {
                cx.act(Act::Ask(Dialog::ForgetToss));
            }
        });
    }
    if let Link::Failed(_) = link {
        ui.add_space(18.0);
        ui.set_max_width(page::READABLE);
        text::paragraph(ui, &HOW_TO_GET_KEYS, 14.0, theme::muted());
    }
}

fn broker_keys(ui: &mut Ui, cx: &mut Cx, state: &mut State) {
    page::section(ui, tr!("Open API 키", "Open API keys"), |_| {});
    ui.spacing_mut().item_spacing = SPACING;
    let (id_field, secret_field) = (Id::new("toss id"), Id::new("toss secret"));
    let width = ui.available_width();
    let secret = |name| Field {
        is_secret: true,
        hint: tr!("붙여 넣기", "Paste here"),
        ..Field::new(name, width)
    };
    let id = secret(tr!("토스증권 client_id", "Toss Securities client_id"));
    let mut is_entered = labeled(ui, id_field, "client_id", id, &mut state.toss_id);
    let key = secret(tr!(
        "토스증권 client_secret",
        "Toss Securities client_secret"
    ));
    is_entered |= labeled(
        ui,
        secret_field,
        "client_secret",
        key,
        &mut state.toss_secret,
    );
    let is_ready = !state.toss_id.trim().is_empty() && !state.toss_secret.trim().is_empty();
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        let connect = Button::new(tr!("연결", "Connect"))
            .named(tr!("토스증권 연결", "Connect Toss Securities"))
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
        web_button(ui, cx, tr!("Open API 안내", "Open API guide"), TOSS_GUIDE);
    });
}

/// Leads to the question whether a key shall be deleted.
fn forget_button(ui: &mut Ui, name: &str) -> bool {
    let button = Button::new(tr!("키 삭제", "Delete key"))
        .named(name)
        .icon(Icon::Trash);
    button.show(ui).clicked()
}

fn web_button(ui: &mut Ui, cx: &mut Cx, text: &str, address: &str) {
    let button = Button::new(text).icon(Icon::Out).emphasis(Emphasis::Quiet);
    let response = button.show(ui).on_hover_text(address);
    if response.clicked() {
        cx.act(Act::Browse(address.into()));
    }
}

const ROW: f32 = 40.0;

/// Which account is used, as there may be several.
fn accounts(ui: &mut Ui, cx: &mut Cx) {
    let store = cx.store;
    page::section(ui, tr!("계좌", "Account"), |_| {});
    if store.accounts.is_empty() {
        text::paragraph(
            ui,
            tr!("계좌를 불러오고 있습니다.", "Loading accounts."),
            14.0,
            theme::muted(),
        );
        return;
    }
    for account in &store.accounts {
        let is_chosen = store.account == Some(account.id);
        let name = format!("{} {}", account.kind, account.label);
        let row = page::choice_row(ui, account.id, ROW, &name, is_chosen, |ui, rect, on| {
            text::paint_choice(ui, rect.left_center(), rect.width(), &name, 14.5, on);
        });
        if row.clicked() && !is_chosen {
            cx.send(Command::SelectAccount(account.id));
        }
    }
}

fn dart(ui: &mut Ui, cx: &mut Cx, state: &mut State) {
    let link = cx.store.link(Source::Dart);
    let title = ["OpenDART", tr!("국내 공시와 재무제표", "Korean companies")];
    section(ui, title, Some(link), |ui| {
        if let Link::Failed(why) = link {
            note(ui, why, Note::Problem);
        }
        if matches!(link, Link::Connected | Link::Connecting) {
            let text = tr!(
                "국내 기업의 공시와 재무제표를 받고 있습니다.",
                "Receiving filings and financials of Korean companies."
            );
            text::paragraph(ui, text, 14.0, theme::muted());
            if forget_button(ui, tr!("OpenDART 키 삭제", "Delete OpenDART key")) {
                cx.act(Act::Ask(Dialog::ForgetDart));
            }
            return;
        }
        let text = tr!(
            "금융감독원이 무료로 주는 인증키를 넣으면 국내 종목의 공시와 지표가 보입니다.",
            "With a free key from the Korean financial regulator (FSS), Korean stocks show filings and figures."
        );
        text::paragraph(ui, text, 14.0, theme::muted());
        let id = Id::new("dart key");
        let field = Field {
            is_secret: true,
            hint: tr!("40자리 인증키 붙여 넣기", "Paste the 40-character key"),
            ..Field::new(tr!("OpenDART 인증키", "OpenDART key"), ui.available_width())
        };
        let is_entered = labeled(ui, id, tr!("인증키", "Key"), field, &mut state.dart);
        let is_ready = !state.dart.trim().is_empty();
        ui.horizontal(|ui| {
            let save = Button::new(tr!("저장", "Save"))
                .named(tr!("OpenDART 키 저장", "Save OpenDART key"));
            let is_clicked = save.enabled(is_ready).width(110.0).show(ui).clicked();
            if is_ready && (is_clicked || is_entered) {
                let key = take_secret(ui.ctx(), id, &mut state.dart);
                cx.send(Command::SaveDartKey(key));
            }
            web_button(ui, cx, tr!("인증키 신청", "Get a key"), DART_GUIDE);
        });
    });
}

fn sec(ui: &mut Ui, cx: &mut Cx, state: &mut State) {
    let link = cx.store.link(Source::Sec);
    let title = ["SEC EDGAR", tr!("미국 공시와 재무제표", "US companies")];
    section(ui, title, Some(link), |ui| {
        if let Link::Failed(why) = link {
            note(ui, why, Note::Problem);
        }
        let text = tr!(
            "키 없이 쓸 수 있습니다. 다만 SEC는 요청에 연락처를 적어 달라고 하며, 없으면 일부 요청을 거절합니다. 적은 이메일은 SEC에만 보냅니다.",
            "Works without a key. The SEC asks for a contact with each request, though, and rejects some without one. Your email is only sent to the SEC."
        );
        text::paragraph(ui, text, 14.0, theme::muted());
        let id = Id::new("sec contact");
        let field = Field {
            hint: tr!("선택 사항", "Optional"),
            ..Field::new(
                tr!("SEC에 보낼 이메일", "Email for the SEC"),
                ui.available_width(),
            )
        };
        let is_entered = labeled(
            ui,
            id,
            tr!("연락처 이메일", "Contact email"),
            field,
            &mut state.contact,
        );
        let contact = state.contact.trim();
        let is_ready = contact.is_empty() || contact.contains('@');
        let save = Button::new(tr!("저장", "Save"))
            .named(tr!("SEC 연락처 저장", "Save SEC contact"))
            .width(110.0);
        let is_clicked = save.enabled(is_ready).show(ui).clicked();
        if is_ready && (is_clicked || is_entered) {
            cx.send(Command::SetSecContact(contact.to_owned()));
            let title = if contact.is_empty() {
                tr!("SEC 연락처를 지웠습니다", "SEC contact removed")
            } else {
                tr!("SEC 연락처를 저장했습니다", "SEC contact saved")
            };
            cx.act(Act::Tell(Tone::Done, title.into(), String::new()));
        }
    });
}

fn tiingo(ui: &mut Ui, cx: &mut Cx, state: &mut State) {
    let link = cx.store.link(Source::Tiingo);
    section(
        ui,
        ["Tiingo", tr!("미국 배당 기록", "US dividend history")],
        Some(link),
        |ui| {
            if let Link::Failed(why) = link {
                note(ui, why, Note::Problem);
            }
            if matches!(link, Link::Connected | Link::Connecting) {
                let text = tr!(
                    "미국 주식의 배당과 ETF의 분배금을 받고 있습니다.",
                    "Receiving dividends of US stocks and distributions of ETFs."
                );
                text::paragraph(ui, text, 14.0, theme::muted());
                if forget_button(ui, tr!("Tiingo 토큰 삭제", "Delete Tiingo token")) {
                    cx.act(Act::Ask(Dialog::ForgetTiingo));
                }
                return;
            }
            let text = tr!(
                "무료로 가입해 받은 토큰을 넣으면 미국 주식의 배당과 ETF의 분배금이 보입니다.",
                "With the token of a free account, US stocks show dividends and ETFs their distributions."
            );
            text::paragraph(ui, text, 14.0, theme::muted());
            let id = Id::new("tiingo token");
            let field = Field {
                is_secret: true,
                hint: tr!("토큰 붙여 넣기", "Paste the token"),
                ..Field::new(tr!("Tiingo 토큰", "Tiingo token"), ui.available_width())
            };
            let is_entered = labeled(ui, id, tr!("토큰", "Token"), field, &mut state.tiingo);
            let is_ready = !state.tiingo.trim().is_empty();
            ui.horizontal(|ui| {
                let save = Button::new(tr!("저장", "Save"))
                    .named(tr!("Tiingo 토큰 저장", "Save Tiingo token"));
                let is_clicked = save.enabled(is_ready).width(110.0).show(ui).clicked();
                if is_ready && (is_clicked || is_entered) {
                    let key = take_secret(ui.ctx(), id, &mut state.tiingo);
                    cx.send(Command::SaveFundKey(key));
                }
                web_button(ui, cx, tr!("토큰 발급", "Get a token"), TIINGO_GUIDE);
            });
        },
    );
}

/// Whether everything is light or dark.
fn screen(ui: &mut Ui, cx: &mut Cx) {
    section(ui, [tr!("화면", "Display"), ""], None, |ui| {
        let mut choices = cx.choices.clone();
        let ways = [
            Choice::new(Appearance::Light, tr!("라이트", "Light")),
            Choice::new(Appearance::Dark, tr!("다크", "Dark")),
            Choice::new(Appearance::System, tr!("시스템 설정", "System")),
        ];
        if segmented(ui, &mut choices.appearance, &ways, 40.0).changed() {
            cx.act(Act::Arrange(choices));
        }
        let text = tr!(
            "시스템 설정은 Windows에서 고른 모드를 따라 바뀝니다.",
            "System follows the mode chosen in Windows."
        );
        text::paragraph(ui, text, 14.0, theme::muted());
    });
}

/// The language comes with the next start, as the engine has already said much in this one. So
/// that is said in the language that was chosen.
fn language(ui: &mut Ui, cx: &mut Cx) {
    section(ui, [tr!("언어", "Language"), ""], None, |ui| {
        let mut choices = cx.choices.clone();
        let ways = [
            Choice::new(Language::Korean, "한국어"),
            Choice::new(Language::English, "English"),
        ];
        if segmented(ui, &mut choices.language, &ways, 40.0).changed() {
            cx.act(Act::Arrange(choices.clone()));
        }
        if choices.language == vs_core::language() {
            return;
        }
        let (text, button) = match choices.language {
            Language::Korean => ("앱을 다시 시작하면 한국어로 바뀝니다.", "다시 시작"),
            Language::English => ("The app will be in English after a restart.", "Restart"),
        };
        text::paragraph(ui, text, 14.0, theme::muted());
        if Button::new(button).width(110.0).show(ui).clicked() {
            cx.act(Act::Restart);
        }
    });
}

/// Which tool answers questions, if any. The user signs in there and never here.
fn assistant(ui: &mut Ui, cx: &mut Cx) {
    let store = cx.store;
    section(ui, [tr!("AI 도우미", "AI assistant"), ""], None, |ui| {
        let text = tr!(
            "회사를 정리하고, 공시를 한국어로 요약하고, 내 종목의 뉴스를 브리핑하고, 질문에 답합니다. 글만 쓰며 주문하거나 규칙을 만들지 못합니다.",
            "Describes companies, sums up filings, briefs you on the news of your stocks and answers questions. It only writes, and can neither order nor make rules."
        );
        text::paragraph(ui, text, 14.0, theme::muted());
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            let tools = AiTool::ALL.map(Some);
            for tool in [None].into_iter().chain(tools) {
                tool_row(ui, cx, tool);
            }
        });
        if let Some(tool) = store.ai.tool {
            tool_problem(ui, cx, tool);
            model(ui, cx);
            private_amounts(ui, cx);
            payouts(ui, cx, tool);
        }
        let text = tr!(
            "API 키 없이, 이 컴퓨터에 설치된 Claude Code나 Codex에 로그인해 둔 구독을 씁니다. 앱은 그 로그인 정보를 읽거나 저장하지 않습니다.",
            "Uses the subscription you are signed in with in Claude Code or Codex on this computer, without an API key. The app never reads or stores those sign-ins."
        );
        text::paragraph(ui, text, 14.0, theme::muted());
    });
}

fn tool_row(ui: &mut Ui, cx: &mut Cx, tool: Option<AiTool>) {
    let store = cx.store;
    let is_chosen = store.ai.tool == tool;
    let (name, about) = match tool {
        None => (tr!("사용 안 함", "Off"), ""),
        Some(AiTool::Claude) => ("Claude", tr!("Claude 구독으로", "with a Claude plan")),
        Some(AiTool::Codex) => ("Codex", tr!("ChatGPT 구독으로", "with a ChatGPT plan")),
    };
    let link = tool.and_then(|tool| store.ai_links.get(&tool));
    let state = link.map(|link| match link {
        Link::Missing => (tr!("설치되지 않음", "Not installed"), theme::muted(), link),
        Link::Connecting => (tr!("확인하는 중", "Checking"), theme::muted(), link),
        Link::Connected => (tr!("사용 가능", "Ready"), theme::text(), link),
        Link::Failed(_) => (tr!("확인 필요", "Needs attention"), theme::text(), link),
    });
    let row = page::choice_row(ui, ("tool", tool), ROW, name, is_chosen, |ui, rect, on| {
        let (left, width) = (rect.left_center(), rect.width());
        let (name, _) = text::paint_choice(ui, left, width, name, 14.5, on);
        let at = pos2(name.right() + 8.0, rect.center().y);
        let mut end = rect.right();
        if let Some((word, color, link)) = state {
            let (at, font) = (rect.right_center(), theme::regular(14.0));
            let word = text::paint(ui, at, Align2::RIGHT_CENTER, word, font, color);
            chrome::paint_link(ui, word.left_center() - vec2(11.0, 0.0), link);
            end = word.left() - 26.0;
        }
        let font = theme::regular(14.0);
        text::paint_elided(ui, at, end - at.x, about, font, theme::muted());
    });
    if row.clicked() && !is_chosen {
        cx.send(Command::SetAi(AiSettings { tool, ..store.ai }));
    }
}

/// Which of its models answers and how long it thinks, as soon as the tool has said which ones
/// there are.
fn model(ui: &mut Ui, cx: &mut Cx) {
    let Some((tool, models)) = ai::models(cx.store) else {
        return;
    };
    let name = models.current().map_or("", |model| &model.name);
    let row = setting(ui, tr!("모델", "Model"), name, &ai::models_label(models));
    menus::menu(
        &row,
        tr!("AI 모델", "AI model"),
        RectAlign::BOTTOM_END,
        |ui| {
            ai::model_choices(ui, cx, tool, models);
        },
    );
    let Some(effort) = models.effort() else {
        return;
    };
    let label = trf!(
        "추론 강도 고르기, 지금 {}",
        "Choose reasoning effort, now {}",
        effort.name()
    );
    let row = setting(
        ui,
        tr!("추론 강도", "Reasoning effort"),
        effort.name(),
        &label,
    );
    menus::menu(
        &row,
        tr!("추론 강도", "Reasoning effort"),
        RectAlign::BOTTOM_END,
        |ui| {
            menus::heading(
                ui,
                tr!(
                    "높을수록 오래 생각하고 한도를 더 씁니다",
                    "Higher thinks longer and uses more of your limit"
                ),
            );
            ai::effort_choices(ui, cx, tool, models);
        },
    );
}

/// A line with what is chosen. It opens the others.
fn setting(ui: &mut Ui, title: &str, name: &str, label: &str) -> Response {
    page::row(ui, title, ROW, label, |ui, rect, _| {
        let font = theme::semibold(14.5);
        let at = rect.left_center();
        let end = text::paint(ui, at, Align2::LEFT_CENTER, title, font, theme::text());
        let sign = rect.right_center() - vec2(3.0, 0.0);
        paint_icon(ui.painter(), sign, 12.0, Icon::Choose, theme::muted());
        let right = sign.x - 11.0;
        let room = right - end.right() - 12.0;
        let name = text::elided(ui, name, theme::regular(14.5), room);
        let at = pos2(right, rect.center().y);
        text::put(ui.painter(), at, Align2::RIGHT_CENTER, name, theme::text());
    })
}

/// Why the chosen tool can't answer, and what the user can do about it.
fn tool_problem(ui: &mut Ui, cx: &mut Cx, tool: AiTool) {
    let (why, is_missing) = match cx.store.ai_links.get(&tool) {
        Some(Link::Missing) => {
            let (program, command) = match tool {
                AiTool::Claude => ("Claude Code", "claude auth login"),
                AiTool::Codex => ("Codex CLI", "codex login"),
            };
            let text = trf!(
                "{program}가 설치되어 있지 않습니다. 설치한 뒤 터미널에서 {command}으로 로그인하고 다시 확인해 주세요.",
                "{program} is not installed. Install it, sign in with {command} in a terminal, and check again."
            );
            (text, true)
        }
        Some(Link::Failed(why)) => (why.clone(), false),
        Some(Link::Connecting | Link::Connected) | None => return,
    };
    note(ui, &why, Note::Problem);
    ui.horizontal(|ui| {
        // The engine looks at both tools again whenever the settings arrive.
        let again = Button::new(tr!("다시 확인", "Check again"))
            .named(tr!("AI 도구 다시 확인", "Check AI tools again"));
        if again.icon(Icon::Refresh).show(ui).clicked() {
            cx.send(Command::SetAi(cx.store.ai));
        }
        if is_missing {
            let guide = match tool {
                AiTool::Claude => CLAUDE_GUIDE,
                AiTool::Codex => CODEX_GUIDE,
            };
            web_button(ui, cx, tr!("설치 안내", "How to install"), guide);
        }
    });
}

fn private_amounts(ui: &mut Ui, cx: &mut Cx) {
    let mut settings = cx.store.ai;
    let about = tr!(
        "질문과 브리핑에 내 보유 수량, 평가금액, 손익을 함께 보냅니다. 끄면 종목 이름만 보냅니다.",
        "Sends your share counts, values and P/L with questions and briefings. When off, only the names of your stocks are sent."
    );
    let label = tr!("보유 수량·금액도 보내기", "Send holdings and amounts");
    if permission(ui, label, about, &mut settings.shares_amounts) {
        cx.send(Command::SetAi(settings));
    }
}

/// The terms of Tiingo allow it only if the tool doesn't learn from it, and the user has to make
/// sure of that.
fn payouts(ui: &mut Ui, cx: &mut Cx, tool: AiTool) {
    let mut settings = cx.store.ai;
    let mut is_on = settings.shares_payouts();
    if !is_on && *cx.store.link(Source::Tiingo) != Link::Connected {
        return;
    }
    let (name, place) = match tool {
        AiTool::Claude => ("Claude", CLAUDE_PRIVACY),
        AiTool::Codex => ("ChatGPT", CHATGPT_PRIVACY),
    };
    let about = trf!(
        "Tiingo 약관은 AI가 학습에 쓰지 않을 때만 허용합니다. {name}에서 내 대화를 학습에 쓰는 설정이 꺼져 있는지 확인한 뒤 켜 주세요.",
        "Tiingo's terms only allow this if the AI does not learn from it. Make sure that training on your chats is off in {name} before you turn this on."
    );
    if permission(
        ui,
        tr!("ETF 분배금도 보내기", "Send ETF distributions"),
        &about,
        &mut is_on,
    ) {
        settings.untrained = is_on.then_some(tool);
        cx.send(Command::SetAi(settings));
    }
    web_button(
        ui,
        cx,
        &trf!("{name} 학습 설정", "{name} training settings"),
        place,
    );
}

/// What is only sent if the user wants that. Returns whether that has changed.
fn permission(ui: &mut Ui, label: &str, about: &str, is_on: &mut bool) -> bool {
    let width = ui.available_width();
    let words = text::wrapped(ui, about, theme::regular(14.0), width - 62.0, 4);
    let size = vec2(width, (26.0 + words.size().y).max(44.0));
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let at = pos2(rect.left(), rect.top() + 11.0);
    let font = theme::semibold(14.5);
    text::paint(ui, at, Align2::LEFT_CENTER, label, font, theme::text());
    let at = pos2(rect.left(), rect.top() + 26.0);
    ui.painter().galley(at, words, theme::muted());
    let place = Rect::from_min_size(pos2(rect.right() - 46.0, rect.top()), vec2(46.0, 26.0));
    inside(ui, label, place, Layout::default(), |ui| {
        switch(ui, is_on, label).changed()
    })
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
        [tr!("실거래 한도", "Live limits"), ""],
        None,
        |ui| {
            let text = tr!(
                "실제 돈으로 나가는 모든 주문에 적용됩니다. 자동매매 규칙이 내는 주문도 같습니다. 달러 주문은 환율로 바꿔 계산합니다.",
                "Apply to every order with real money, also to those of automatic rules. Orders in USD are converted at the exchange rate."
            );
            text::paragraph(ui, text, 14.0, theme::muted());
            let width = ui.available_width();
            let number = |name, unit| Field {
                is_number: true,
                unit,
                ..Field::new(name, width)
            };
            let id = Id::new("limits");
            let field = number(
                tr!("주문 한 건의 한도", "Limit per order"),
                tr!("원", "KRW"),
            );
            labeled(
                ui,
                id.with(0),
                tr!("주문 한 건", "Per order"),
                field,
                &mut fields.per_order,
            );
            let field = number(tr!("하루 매수 한도", "Daily buy limit"), tr!("원", "KRW"));
            labeled(
                ui,
                id.with(1),
                tr!("하루 매수 합계", "Buys per day"),
                field,
                &mut fields.per_day,
            );
            let field = number(tr!("하루 주문 횟수", "Orders per day"), tr!("회", ""));
            labeled(
                ui,
                id.with(2),
                tr!("하루 주문 횟수", "Orders per day"),
                field,
                &mut fields.orders,
            );
            let typed = fields.limits();
            let is_new = typed.as_ref().is_some_and(|typed| *typed != fields.from);
            let save = Button::new(tr!("한도 저장", "Save limits"))
                .enabled(is_new)
                .width(110.0);
            if let (true, Some(typed)) = (save.show(ui).clicked(), typed) {
                cx.send(Command::SetLimits(typed));
            }
        },
    );
}

/// What still trades at the broker although nothing can be ordered here any more.
fn left_over(ui: &mut Ui, cx: &mut Cx) {
    if !cx.store.has_live() {
        return;
    }
    section(
        ui,
        [tr!("남은 주문과 규칙", "Remaining orders and rules"), ""],
        None,
        |ui| {
            let text = tr!(
                "토스증권에 남은 미체결 주문과 자동매매 규칙은 매매를 꺼 둔 동안에도 계속됩니다. '모두 중지'는 이 앱에서 낸 것만 취소합니다.",
                "Open orders and automatic rules left at Toss Securities go on while trading is off. 'Stop all' only cancels those made in this app."
            );
            text::paragraph(ui, text, 14.0, theme::muted());
            let stop = Button::new(tr!("모두 중지", "Stop all")).icon(Icon::Stop);
            if stop.show(ui).clicked() {
                cx.send(Command::StopAll);
            }
        },
    );
}

fn paper(ui: &mut Ui, cx: &mut Cx) {
    let store = cx.store;
    section(ui, [tr!("모의투자", "Paper trading"), ""], None, |ui| {
        let text = tr!(
            "가상의 돈으로 주문과 규칙을 연습합니다. 어떤 주문도 이 컴퓨터를 떠나지 않습니다. 앱은 언제나 모의투자로 시작합니다.",
            "Practice orders and rules with virtual money. No order leaves this computer. The app always starts in paper trading."
        );
        text::paragraph(ui, text, 14.0, theme::muted());
        if let Some(p) = &store.paper_portfolio {
            let total = super::account::total(p);
            let won = total.and_then(|total| super::account::in_krw(p, total));
            let value = won.map_or(format::UNKNOWN.into(), |won| {
                own::sum(Currency::Krw, won.round())
            });
            let name = match p.origin {
                Origin::Sample => tr!("가상 자산 (예시)", "Virtual assets (sample)"),
                Origin::Live => tr!("가상 자산", "Virtual assets"),
            };
            page::fact(ui, name, &value, theme::text());
        }
        let reset =
            Button::new(tr!("모의투자 처음부터", "Reset paper trading")).icon(Icon::Refresh);
        if reset.show(ui).clicked() {
            cx.act(Act::Ask(Dialog::ResetPaper));
        }
    });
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
        Dialog::Storage => ("storage", 480.0),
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
            Dialog::Storage => storage(ui, cx),
            Dialog::DeleteRule { id, name } => {
                let text = trf!(
                    "'{name}' 규칙과 그 기록을 삭제합니다. 이미 낸 주문은 그대로입니다.",
                    "Deletes the rule '{name}' and its history. Orders already made stay."
                );
                let command = Command::DeleteRule(id.clone());
                let action = (Icon::Trash, tr!("삭제", "Delete"));
                question(
                    ui,
                    cx,
                    tr!("규칙을 삭제할까요?", "Delete this rule?"),
                    &text,
                    action,
                    command,
                )
            }
            Dialog::ResetPaper => {
                let text = tr!(
                    "모의투자의 보유 종목과 주문을 지우고 처음 금액으로 되돌립니다. 모의 규칙은 지우지 않고 모두 멈춥니다. 실제 계좌는 바뀌지 않습니다.",
                    "Clears the holdings and orders of paper trading and returns to the initial cash. Paper rules are kept but all stopped. Your real account does not change."
                );
                let command = Command::ResetPaper;
                let action = (Icon::Refresh, tr!("처음부터", "Reset"));
                question(
                    ui,
                    cx,
                    tr!("모의투자를 처음부터 할까요?", "Reset paper trading?"),
                    text,
                    action,
                    command,
                )
            }
            Dialog::ForgetToss => {
                let text = match cx.trades || cx.store.has_live() {
                    true => {
                        tr!(
                            "이 컴퓨터에서 키를 지우고 예시 화면으로 돌아갑니다. 토스증권에 등록된 실거래 규칙과 주문은 계속되니, 필요하면 먼저 '모두 중지'를 누르세요.",
                            "Deletes the keys from this computer and returns to the samples. Live rules and orders at Toss Securities go on, so press 'Stop all' first if needed."
                        )
                    }
                    false => {
                        tr!(
                            "이 컴퓨터에서 키를 지우고 예시 화면으로 돌아갑니다. 토스증권 계좌는 그대로입니다.",
                            "Deletes the keys from this computer and returns to the samples. Your account at Toss Securities does not change."
                        )
                    }
                };
                let command = Command::DeleteTossKeys;
                let action = (Icon::Trash, tr!("키 삭제", "Delete key"));
                question(
                    ui,
                    cx,
                    tr!("토스증권 키를 삭제할까요?", "Delete Toss Securities keys?"),
                    text,
                    action,
                    command,
                )
            }
            Dialog::ForgetDart => {
                let text = tr!(
                    "이 컴퓨터에서 키를 지웁니다. 국내 공시와 재무제표를 더는 받지 않습니다.",
                    "Deletes the key from this computer. Korean filings and financials will no longer be loaded."
                );
                let command = Command::DeleteDartKey;
                let action = (Icon::Trash, tr!("키 삭제", "Delete key"));
                question(
                    ui,
                    cx,
                    tr!("OpenDART 키를 삭제할까요?", "Delete OpenDART key?"),
                    text,
                    action,
                    command,
                )
            }
            Dialog::ForgetTiingo => {
                let text = tr!(
                    "이 컴퓨터에서 토큰을 지웁니다. 미국 주식과 ETF의 배당을 더는 받지 않습니다.",
                    "Deletes the token from this computer. Dividends of US stocks and ETFs will no longer be loaded."
                );
                let command = Command::DeleteFundKey;
                let action = (Icon::Trash, tr!("토큰 삭제", "Delete token"));
                question(
                    ui,
                    cx,
                    tr!("Tiingo 토큰을 삭제할까요?", "Delete Tiingo token?"),
                    text,
                    action,
                    command,
                )
            }
            Dialog::Ticket(_) | Dialog::Rule(_) | Dialog::ResumeRule { .. } => false,
        }
    });
    shown.inner && !shown.is_left
}

/// What is kept where, and who gets to know what.
fn storage(ui: &mut Ui, cx: &Cx) -> bool {
    let store = cx.store;
    let stays = !sheet::head(ui, tr!("무엇을 어디에 저장하나", "What is stored where"));
    let assistant = store.ai.tool.map(|tool| {
        let amounts = match store.ai.shares_amounts {
            true => tr!(", 내 보유 수량과 금액", ", your share counts and amounts"),
            false => "",
        };
        let payouts = match store.ai.shares_payouts() {
            true => tr!(", ETF 분배금", ", ETF distributions"),
            false => "",
        };
        let company = match tool {
            AiTool::Claude => "Anthropic",
            AiTool::Codex => "OpenAI",
        };
        trf!(
            "요청할 때마다 필요한 것만 {company}에 보냅니다: 종목 이름과 시세, 지표, 공시, 뉴스, 내 질문{payouts}{amounts}. 계좌번호와 주문은 보내지 않습니다.", "With each request, {company} only gets what it needs: names and quotes of stocks, figures, filings, news, your question{payouts}{amounts}. Account numbers and orders are never sent."
        )
    });
    let facts = [
        [
            tr!("키", "Keys"),
            tr!(
                "Windows 자격 증명 관리자에만 저장합니다. 파일이나 기록에는 남기지 않습니다.",
                "Only in the Windows Credential Manager. Never in files or logs."
            ),
        ],
        [
            match cx.trades {
                true => tr!(
                    "관심 종목, 내 종목 순서, 한도, 모의투자, 화면 설정",
                    "Watchlist, order of holdings, limits, paper trading, display settings"
                ),
                false => tr!(
                    "관심 종목, 내 종목 순서, 화면 설정",
                    "Watchlist, order of holdings, display settings"
                ),
            },
            tr!(
                "이 컴퓨터의 %LOCALAPPDATA%\\value-scope 폴더에 저장합니다.",
                "In the folder %LOCALAPPDATA%\\value-scope on this computer."
            ),
        ],
        [
            tr!("공시와 재무제표", "Filings and financials"),
            tr!(
                "같은 폴더에 12시간 동안 보관해 다시 받지 않습니다. 미국 주식과 ETF의 배당은 약관에 따라 저장하지 않고 볼 때마다 받습니다.",
                "Kept in the same folder for 12 hours, so they are not loaded again. Under the terms of use, dividends of US stocks and ETFs are not stored but loaded each time."
            ),
        ],
        [
            tr!("밖으로 나가는 것", "What leaves this computer"),
            tr!(
                "시세와 계좌는 토스증권, 공시는 DART와 SEC, 미국 주식과 ETF의 배당은 Tiingo, 종목 뉴스는 Google 뉴스, 시장 지표는 발표 기관과 Coinbase에 요청합니다. 그래서 Google은 어떤 종목 이름을 찾는지 알 수 있습니다. 개발자에게 보내는 것은 없습니다.",
                "Requests go to Toss Securities for quotes and your account, to DART and the SEC for filings, to Tiingo for dividends of US stocks and ETFs, to Google News for news on stocks, and to the publishers and Coinbase for market indicators. So Google can see which stock names you look up. Nothing is sent to the developer."
            ),
        ],
    ];
    let assistant = assistant
        .as_deref()
        .map(|text| [tr!("AI가 읽는 것", "What the AI reads"), text]);
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = 5.0;
        for [title, text] in facts.into_iter().chain(assistant) {
            ui.add_space(5.0);
            text::paragraph(ui, title, 14.5, theme::text());
            text::paragraph(ui, text, 14.0, theme::muted());
            ui.add_space(6.0);
        }
    });
    stays
}

fn question(
    ui: &mut Ui,
    cx: &mut Cx,
    title: &str,
    text: &str,
    (icon, action): (Icon, &str),
    command: Command,
) -> bool {
    let mut stays = !sheet::head(ui, title);
    text::paragraph(ui, text, 14.5, theme::muted());
    let half = (ui.available_width() - 8.0) / 2.0;
    ui.horizontal(|ui| {
        stays &= !Button::new(tr!("취소", "Cancel"))
            .large()
            .width(half)
            .show(ui)
            .clicked();
        let button = Button::new(action).icon(icon).large().width(half);
        if button.show(ui).clicked() {
            cx.send(command);
            stays = false;
        }
    });
    stays
}

/// Explains both kinds of money, and switches between them.
fn mode(ui: &mut Ui, cx: &mut Cx) -> bool {
    const SIGN: f32 = 34.0;
    let store = cx.store;
    let is_live = store.mode == TradeMode::Live;
    let title = match is_live {
        true => tr!("지금은 실거래입니다", "Live trading is on"),
        false => tr!("지금은 모의투자입니다", "Paper trading is on"),
    };
    let (sign, is_closed) = sheet::head_after(ui, title, SIGN);
    chrome::paint_sign(ui.painter(), sign.center(), SIGN, is_live);
    let mut stays = !is_closed;
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = 10.0;
        if is_live {
            point(ui, Icon::Warning, tr!("주문을 확인하면 토스증권 계좌의 실제 돈으로 거래합니다.", "Orders you confirm trade with the real money of your Toss Securities account."));
            point(ui, Icon::Refresh, tr!("모의투자로 돌아가도 이미 낸 주문과 실거래 규칙은 남습니다.", "Orders already made and live rules stay when you return to paper trading."));
            point(ui, Icon::Stop, tr!("'모두 중지'는 모든 계좌의 규칙을 멈추고 미체결 주문을 취소한 뒤 모의투자로 돌아갑니다.", "'Stop all' stops the rules of all accounts, cancels open orders and returns to paper trading."));
        } else {
            point(ui, Icon::Check, tr!("가상의 돈으로 연습합니다. 어떤 주문도 토스증권에 가지 않습니다.", "Practice with virtual money. No order goes to Toss Securities."));
            point(ui, Icon::Warning, tr!("실거래를 켜면 확인한 주문이 내 계좌의 실제 돈으로 나갑니다.", "In live trading, orders you confirm use the real money of your account."));
            let text = trf!(
                "주문 한 건은 {}, 하루 매수는 {}, 하루 {}회까지로 제한합니다. 설정에서 바꿀 수 있습니다.",
                "Limited to {} per order, {} of buys per day and {} orders per day. You can change this in settings.",
                own::sum(Currency::Krw, store.limits.per_order),
                own::sum(Currency::Krw, store.limits.per_day),
                store.limits.orders_per_day
            );
            point(ui, Icon::Info, &text);
            point(ui, Icon::Refresh, tr!("앱을 다시 켜면 언제나 모의투자로 시작합니다.", "The app always starts in paper trading."));
            if store.has_live() {
                point(ui, Icon::Stop, tr!("남아 있는 실주문과 실거래 규칙은 지금도 계속됩니다. '모두 중지'로 멈출 수 있습니다.", "Remaining live orders and rules still go on. 'Stop all' ends them."));
            }
        }
        for left in &store.elsewhere {
            point(ui, Icon::Info, &trade::elsewhere(left));
        }
    });
    if is_live {
        let button = Button::new(tr!("모의투자로 돌아가기", "Return to paper trading"))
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
        let button = Button::new(tr!("설정에서 연결하기", "Connect in settings"))
            .icon(Icon::Key)
            .large();
        if button.width(ui.available_width()).show(ui).clicked() {
            cx.act(Act::Go(Page::Settings));
            stays = false;
        }
        return stays;
    }
    if slide_to_confirm(
        ui,
        tr!("밀어서 실거래 켜기", "Slide to trade live"),
        ui.available_width(),
        true,
    ) {
        cx.send(Command::SetMode(TradeMode::Live));
        return false;
    }
    stays
}

fn why_not_live(store: &Store) -> Option<&'static str> {
    match store.link(Source::Toss) {
        Link::Connected => None,
        Link::Connecting => Some(tr!(
            "토스증권에 연결하고 있습니다. 연결되면 실거래를 켤 수 있습니다.",
            "Connecting to Toss Securities. You can go live once it is connected."
        )),
        Link::Missing => Some(tr!(
            "실거래를 켜려면 먼저 토스증권 키를 연결해야 합니다.",
            "Connect your Toss Securities keys first to trade live."
        )),
        Link::Failed(_) => Some(tr!(
            "토스증권에 연결되지 않아 실거래를 켤 수 없습니다.",
            "You can't trade live while Toss Securities is not connected."
        )),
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
