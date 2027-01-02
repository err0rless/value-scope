//! What can go wrong with a request, and what to tell the user.

use std::time::Duration;
use vs_core::{tr, trf};

use serde_json::Value;

use crate::wire::{Fields, clock, grouped, number};

#[derive(Clone, Debug, PartialEq)]
pub enum Failure {
    /// The app closes, the keys have changed or the user has stopped everything. Nothing
    /// was sent.
    Stopped,
    /// It took too long until it could leave, so it hasn't. Prices may have changed since.
    Late,
    /// There was no connection, so nothing has arrived.
    Offline,
    /// The request may have arrived, but there was no answer.
    Lost,
    /// Something answered that isn't the API, such as an error page on the way to it.
    Strange(u16),
    Refused(Refusal),
    /// Another program keeps replacing the token.
    Contested,
}

/// An error that the API itself answered.
#[derive(Clone, Debug, PartialEq)]
pub struct Refusal {
    pub status: u16,
    pub code: String,
    pub message: String,
    pub data: Value,
    pub retry_after: Option<Duration>,
}

impl Failure {
    pub fn refusal(&self) -> Option<&Refusal> {
        match self {
            Self::Refused(refusal) => Some(refusal),
            _ => None,
        }
    }

    pub fn is(&self, code: &str) -> bool {
        self.refusal().is_some_and(|r| r.code == code)
    }

    /// About the connection or the keys, not about what was asked.
    pub fn is_general(&self) -> bool {
        match self {
            Self::Stopped | Self::Late => false,
            Self::Offline | Self::Lost | Self::Strange(_) | Self::Contested => true,
            Self::Refused(r) => {
                matches!(r.status, 401 | 500..)
                    || matches!(
                        r.code.as_str(),
                        "ip-not-allowed" | "access_denied" | "invalid_client" | "edge-blocked"
                    )
            }
        }
    }

    /// Trying again by itself can't help: the user has to change something first.
    pub fn is_lasting(&self) -> bool {
        match self {
            Self::Contested => true,
            Self::Refused(r) => matches!(
                r.code.as_str(),
                "invalid_client"
                    | "invalid_request"
                    | "unsupported_grant_type"
                    | "edge-blocked"
                    | "login-user-not-found"
                    | "forbidden"
            ),
            _ => false,
        }
    }

    /// What is wrong and what the user can do about it.
    pub fn text(&self) -> String {
        match self {
            Self::Stopped => {
                tr!("중지되어 보내지 않았습니다.", "Stopped before it was sent.").into()
            }
            Self::Late => tr!(
                "보내기까지 너무 오래 걸려 보내지 않았습니다. 가격을 확인하고 다시 시도해 \
                           주세요.",
                "Not sent, because it took too long to leave. Check the price and \
                     try again."
            )
            .into(),
            Self::Offline => tr!(
                "토스증권에 연결할 수 없습니다. 인터넷 연결을 확인해 주세요.",
                "Can't connect to Toss Securities. Check your internet connection."
            )
            .into(),
            Self::Lost => tr!(
                "토스증권에서 응답이 오지 않습니다. 잠시 후 다시 시도해 주세요.",
                "Toss Securities isn't answering. Try again in a moment."
            )
            .into(),
            Self::Strange(status) => trf!(
                "토스증권에서 알 수 없는 응답이 왔습니다 (HTTP {status}). 잠시 후 다시 시도해 주세요.",
                "Toss Securities sent an unknown answer (HTTP {status}). Try again \
                     in a moment."
            ),
            Self::Contested => tr!(
                "다른 프로그램이 같은 키로 접속해 연결이 계속 끊깁니다. 그 프로그램을 \
                 종료하거나 이 앱 전용 키를 발급한 뒤 다시 연결해 주세요.",
                "Another program uses the same key, so the connection keeps \
                     dropping. Close that program or issue a key only for this app, then \
                     connect again."
            )
            .into(),
            Self::Refused(refusal) => refusal.text(),
        }
    }
}

impl Refusal {
    fn text(&self) -> String {
        let text = match self.code.as_str() {
            "invalid_client" => {
                tr!(
                    "키가 올바르지 않습니다. 토스증권 웹 > 설정 > Open API의 복사 버튼으로 \
                 client_id와 client_secret을 다시 붙여 넣어 주세요.",
                    "The key is wrong. Paste client_id and client_secret again with the \
                     copy buttons at Toss Securities web > Settings > Open API."
                )
            }
            "invalid_request" | "unsupported_grant_type" => {
                tr!(
                    "키 형식이 올바르지 않습니다. client_id와 client_secret을 빠짐없이 입력해 주세요.",
                    "The key has the wrong format. Enter client_id and client_secret in \
                     full."
                )
            }
            "edge-blocked" if self.status == 403 => {
                tr!(
                    "토스증권이 요청을 차단했습니다. 키 입력란에 다른 문자열이 들어가지 않았는지 \
                 확인해 주세요.",
                    "Toss Securities blocked the request. Check that no other text is in \
                     the key fields."
                )
            }
            "access_denied" | "ip-not-allowed" => {
                tr!(
                    "허용되지 않은 IP 주소입니다. 토스증권 웹 > 설정 > Open API > 허용 IP 관리에 이 \
                 컴퓨터의 현재 공인 IP를 추가한 뒤 다시 연결해 주세요.",
                    "This IP address isn't allowed. Add the current public IP of this \
                     computer at Toss Securities web > Settings > Open API > Allowed \
                     IPs, then connect again."
                )
            }
            "order-blocked" => {
                tr!(
                    "Open API 주문이 일시 정지되어 있습니다. 토스증권 앱 또는 웹의 Open API \
                 설정에서 해제한 뒤 다시 주문해 주세요.",
                    "Open API orders are suspended. Lift that in the Open API settings \
                     of the Toss Securities app or website, then order again."
                )
            }
            "maintenance" => {
                return match self.data.number("retryAfterSeconds") {
                    Some(seconds) => trf!(
                        "토스증권 시스템 점검 중입니다. 약 {}분 뒤에 다시 시도해 주세요.",
                        "Toss Securities is down for maintenance. Try again in about \
                             {} min.",
                        (seconds / rust_decimal::dec!(60)).ceil()
                    ),
                    None => tr!(
                        "토스증권 시스템 점검 중입니다. 잠시 후 다시 시도해 주세요.",
                        "Toss Securities is down for maintenance. Try again in a moment."
                    )
                    .into(),
                };
            }
            "internal-error" => {
                tr!(
                    "토스증권 서버에 일시적인 문제가 있습니다. 잠시 후 다시 시도해 주세요.",
                    "Toss Securities has a temporary server problem. Try again in a \
                     moment."
                )
            }
            "rate-limit-exceeded" | "edge-rate-limit-exceeded" => {
                tr!(
                    "요청이 몰려 잠시 제한되었습니다. 잠시 후 다시 시도해 주세요.",
                    "Too many requests, so they are limited for now. Try again in a \
                     moment."
                )
            }
            "invalid-token" | "expired-token" | "token-revoked" => {
                tr!(
                    "인증이 만료되었습니다. 다시 시도해 주세요.",
                    "The sign-in has expired. Try again."
                )
            }
            "login-user-not-found" => {
                tr!(
                    "키에 연결된 사용자를 찾을 수 없습니다. 토스증권 웹에서 키를 새로 발급해 주세요.",
                    "The user of this key can't be found. Issue a new key on the Toss \
                     Securities website."
                )
            }
            "forbidden" => {
                tr!(
                    "이 키에 필요한 권한이 없습니다. 토스증권 웹의 Open API 설정을 확인해 주세요.",
                    "This key lacks a permission it needs. Check the Open API settings \
                     on the Toss Securities website."
                )
            }
            "account-not-found" => tr!(
                "계좌를 찾을 수 없습니다. 다시 연결해 주세요.",
                "The account can't be found. Connect again."
            ),
            "unsupported-account-type" => tr!(
                "종합매매 계좌만 사용할 수 있습니다.",
                "Only brokerage accounts can be used."
            ),
            "stock-not-found" => tr!(
                "토스증권에 없는 종목입니다.",
                "Toss Securities doesn't have this stock."
            ),
            "insufficient-buying-power" => {
                tr!(
                    "주문 가능 금액이 부족합니다. 미국 주식은 달러가 필요하며 자동으로 환전되지 \
                 않습니다.",
                    "Not enough buying power. US stocks need dollars, and won aren't \
                     exchanged automatically."
                )
            }
            "insufficient-sellable-quantity" => tr!(
                "팔 수 있는 수량이 부족합니다.",
                "Not enough shares to sell."
            ),
            "order-hours-closed" => {
                return match self.data.time("retryAfterAt") {
                    Some(at) => trf!(
                        "지금은 주문할 수 없는 시간입니다. {} 이후에 주문할 수 있습니다.",
                        "Orders can't be placed at this time. They can be placed \
                             from {}.",
                        clock(at)
                    ),
                    None => tr!(
                        "지금은 주문할 수 없는 시간입니다.",
                        "Orders can't be placed at this time."
                    )
                    .into(),
                };
            }
            "amount-order-outside-regular-hours" => {
                tr!(
                    "금액 주문은 미국 정규장 시작부터 종료 1시간 전까지만 할 수 있습니다.",
                    "Orders for an amount can only be placed from the start of the US \
                     regular session until 1 hour before its end."
                )
            }
            "fractional-quantity-outside-regular-hours" => {
                tr!(
                    "소수점 수량은 미국 정규장 시작부터 종료 1시간 전까지만 주문할 수 있습니다.",
                    "Orders for part of a share can only be placed from the start of the \
                     US regular session until 1 hour before its end."
                )
            }
            "stock-restricted" => tr!(
                "지금 거래가 제한된 종목입니다.",
                "Trading in this stock is restricted now."
            ),
            "price-out-of-range" => tr!(
                "가격이 상한가와 하한가 사이를 벗어났습니다.",
                "The price is outside today's upper and lower limits."
            ),
            "order-type-not-allowed" => tr!(
                "지금은 이 주문 유형을 쓸 수 없습니다.",
                "This order type can't be used now."
            ),
            "prerequisite-required" => {
                tr!(
                    "이 종목에 필요한 약관 동의나 교육이 끝나지 않았습니다. 토스증권 앱에서 이 \
                 종목의 구매 화면을 열어 등록을 마쳐 주세요.",
                    "Terms or training required for this stock aren't completed. Open \
                     the buy screen of this stock in the Toss Securities app and finish \
                     the registration."
                )
            }
            "market-not-supported-for-stock" => tr!(
                "이 시장에서 거래할 수 없는 종목입니다.",
                "This stock can't be traded on this market."
            ),
            "investor-exchange-not-integrated" => {
                tr!(
                    "토스증권 앱의 거래소 설정이 통합(SOR)이어야 주문할 수 있습니다. 설정을 바꾼 \
                 뒤 다시 주문해 주세요.",
                    "The exchange setting in the Toss Securities app must be integrated \
                     (SOR) to order. Change it, then order again."
                )
            }
            "account-restricted" => tr!(
                "계좌가 거래 제한 상태입니다. 토스증권에 문의해 주세요.",
                "The account is restricted from trading. Contact Toss Securities."
            ),
            "order-limit-exceeded" => tr!(
                "토스증권에 설정된 주문 한도를 넘었습니다.",
                "The order is over the limit set at Toss Securities."
            ),
            "max-order-amount-exceeded" => tr!(
                "한 번에 30억 원까지만 주문할 수 있습니다.",
                "One order can be for ₩3 billion at most."
            ),
            "confirm-high-value-required" => {
                tr!(
                    "1억 원 이상 주문입니다. 금액을 다시 확인하고 주문해 주세요.",
                    "This order is for ₩100 million or more. Check the amount again and \
                     order."
                )
            }
            "opposite-pending-order-exists" => {
                tr!(
                    "같은 종목에 반대 방향의 미체결 주문이 있습니다. 취소되거나 체결된 뒤 다시 \
                 주문해 주세요.",
                    "There is an open order on the opposite side for this stock. Order \
                     again once it is canceled or filled."
                )
            }
            "already-filled" => tr!("이미 체결된 주문입니다.", "This order is already filled."),
            "already-canceled" => tr!("이미 취소된 주문입니다.", "This order is already canceled."),
            "already-modified" => tr!("이미 정정된 주문입니다.", "This order is already changed."),
            "already-rejected" => tr!("이미 거부된 주문입니다.", "This order is already rejected."),
            "already-processing" => tr!(
                "이미 처리 중입니다. 잠시 후 다시 확인해 주세요.",
                "This is already being processed. Check again in a moment."
            ),
            "cancel-restricted" => tr!(
                "취소할 수 없는 주문입니다.",
                "This order can't be canceled."
            ),
            "order-not-found" => tr!(
                "토스증권에 없는 주문입니다.",
                "Toss Securities doesn't have this order."
            ),
            "conditional-order-not-found" => tr!(
                "토스증권에 없는 조건주문입니다.",
                "Toss Securities doesn't have this conditional order."
            ),
            "strategy-not-found" => tr!(
                "토스증권에 없는 전략입니다.",
                "Toss Securities doesn't have this strategy."
            ),
            "duplicate-conditional-order" => {
                tr!(
                    "이 종목에는 이미 손절·익절 조건주문이 있습니다. 종목마다 하나만 등록할 수 \
                 있습니다.",
                    "This stock already has a stop-loss and take-profit order. Only one \
                     can be registered per stock."
                )
            }
            "condition-already-met" => tr!(
                "현재가가 이미 조건을 충족합니다. 가격을 다시 정해 주세요.",
                "The current price already meets the condition. Set another price."
            ),
            "strategy-limit-exceeded" => tr!(
                "전략은 계좌마다 100개까지만 등록할 수 있습니다.",
                "Each account can have 100 strategies at most."
            ),
            _ => return self.unusual(),
        };
        text.into()
    }

    /// What the server says itself, for anything that isn't known here.
    fn unusual(&self) -> String {
        if let Some(tick) = self.data.number("tickSize") {
            let near: Vec<String> = self
                .data
                .list("nearestPrices")
                .iter()
                .filter_map(number)
                .map(grouped)
                .collect();
            let near = near.join(", ");
            return trf!(
                "호가 단위({})에 맞지 않는 가격입니다. 가까운 가격: {near}",
                "The price doesn't fit the tick size ({}). Nearest prices: {near}",
                grouped(tick)
            );
        }
        let message: String = self
            .message
            .chars()
            .filter(|c| !c.is_control())
            .take(200)
            .collect();
        let code: String = self.code.chars().take(60).collect();
        match message.trim() {
            "" => trf!(
                "토스증권이 요청을 거절했습니다 ({code}).",
                "Toss Securities refused the request ({code})."
            ),
            message => message.into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use vs_core::{Language, speak_here};

    use super::*;

    fn refused(status: u16, code: &str, message: &str, data: Value) -> Failure {
        Failure::Refused(Refusal {
            status,
            code: code.into(),
            message: message.into(),
            data,
            retry_after: None,
        })
    }

    #[test]
    fn an_address_that_isnt_allowed_says_where_to_allow_it() {
        for code in ["access_denied", "ip-not-allowed"] {
            let text = refused(403, code, "", Value::Null).text();
            assert!(text.contains("허용 IP 관리"), "{text}");
            assert!(text.contains("공인 IP"), "{text}");
        }
    }

    #[test]
    fn an_unknown_error_shows_what_the_server_says() {
        let text = refused(422, "brand-new", "새로운 제한입니다.\u{7}", Value::Null).text();
        assert_eq!(text, "새로운 제한입니다.");
        let text = refused(422, "brand-new", "", Value::Null).text();
        assert!(text.contains("brand-new"), "{text}");
    }

    #[test]
    fn details_of_an_error_are_used() {
        let data =
            json!({"field": "price", "tickSize": "100", "nearestPrices": ["50100", "50200"]});
        let text = refused(400, "invalid-request", "맞지 않습니다.", data).text();
        assert!(text.contains("100") && text.contains("50,200"), "{text}");
        let data = json!({"retryAfterAt": "2026-01-02T09:00:00+09:00"});
        let text = refused(422, "order-hours-closed", "", data).text();
        assert!(text.contains("1월 2일 09:00"), "{text}");
        let text = refused(500, "maintenance", "", json!({"retryAfterSeconds": 601})).text();
        assert!(text.contains("11분"), "{text}");
    }

    /// Every code that is known, as they stand in the function.
    #[test]
    fn failures_speak_english() {
        let korean = refused(403, "ip-not-allowed", "", Value::Null).text();
        speak_here(Language::English);
        let text = refused(403, "ip-not-allowed", "", Value::Null).text();
        assert_eq!(
            text,
            "This IP address isn't allowed. Add the current public IP of this computer at Toss \
             Securities web > Settings > Open API > Allowed IPs, then connect again."
        );
        assert_ne!(text, korean);
        let source = include_str!("failure.rs");
        let start = source.find("let text = match self.code.as_str()").unwrap();
        let end = source.find("_ => return self.unusual()").unwrap();
        let codes = source[start..end].split('"').skip(1).step_by(2);
        let codes: Vec<&str> = codes
            .filter(|c| c.contains('-') && !c.contains(' '))
            .collect();
        assert!(codes.len() > 30);
        let details =
            json!({"retryAfterSeconds": 601, "retryAfterAt": "2026-01-02T09:00:00+09:00"});
        for code in codes {
            for data in [Value::Null, details.clone()] {
                let text = refused(403, code, "", data).text();
                assert!(!text.contains(|c| ('가'..='힣').contains(&c)), "{text}");
            }
        }
        let closed = refused(422, "order-hours-closed", "", details).text();
        assert!(closed.ends_with("from Jan 2 09:00."), "{closed}");
    }
}
