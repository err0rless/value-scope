//! What can go wrong with a request, and what to tell the user.

use std::time::Duration;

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
            Self::Stopped => "중지되어 보내지 않았습니다.".into(),
            Self::Late => {
                "보내기까지 너무 오래 걸려 보내지 않았습니다. 가격을 확인하고 다시 시도해 \
                           주세요."
                    .into()
            }
            Self::Offline => "토스증권에 연결할 수 없습니다. 인터넷 연결을 확인해 주세요.".into(),
            Self::Lost => "토스증권에서 응답이 오지 않습니다. 잠시 후 다시 시도해 주세요.".into(),
            Self::Strange(status) => format!(
                "토스증권에서 알 수 없는 응답이 왔습니다 (HTTP {status}). 잠시 후 다시 시도해 주세요."
            ),
            Self::Contested => {
                "다른 프로그램이 같은 키로 접속해 연결이 계속 끊깁니다. 그 프로그램을 \
                 종료하거나 이 앱 전용 키를 발급한 뒤 다시 연결해 주세요."
                    .into()
            }
            Self::Refused(refusal) => refusal.text(),
        }
    }
}

impl Refusal {
    fn text(&self) -> String {
        let text = match self.code.as_str() {
            "invalid_client" => {
                "키가 올바르지 않습니다. 토스증권 웹 > 설정 > Open API의 복사 버튼으로 \
                 client_id와 client_secret을 다시 붙여 넣어 주세요."
            }
            "invalid_request" | "unsupported_grant_type" => {
                "키 형식이 올바르지 않습니다. client_id와 client_secret을 빠짐없이 입력해 주세요."
            }
            "edge-blocked" if self.status == 403 => {
                "토스증권이 요청을 차단했습니다. 키 입력란에 다른 문자열이 들어가지 않았는지 \
                 확인해 주세요."
            }
            "access_denied" | "ip-not-allowed" => {
                "허용되지 않은 IP 주소입니다. 토스증권 웹 > 설정 > Open API > 허용 IP 관리에 이 \
                 컴퓨터의 현재 공인 IP를 추가한 뒤 다시 연결해 주세요."
            }
            "order-blocked" => {
                "Open API 주문이 일시 정지되어 있습니다. 토스증권 앱 또는 웹의 Open API \
                 설정에서 해제한 뒤 다시 주문해 주세요."
            }
            "maintenance" => {
                return match self.data.number("retryAfterSeconds") {
                    Some(seconds) => format!(
                        "토스증권 시스템 점검 중입니다. 약 {}분 뒤에 다시 시도해 주세요.",
                        (seconds / rust_decimal::dec!(60)).ceil()
                    ),
                    None => "토스증권 시스템 점검 중입니다. 잠시 후 다시 시도해 주세요.".into(),
                };
            }
            "internal-error" => {
                "토스증권 서버에 일시적인 문제가 있습니다. 잠시 후 다시 시도해 주세요."
            }
            "rate-limit-exceeded" | "edge-rate-limit-exceeded" => {
                "요청이 몰려 잠시 제한되었습니다. 잠시 후 다시 시도해 주세요."
            }
            "invalid-token" | "expired-token" | "token-revoked" => {
                "인증이 만료되었습니다. 다시 시도해 주세요."
            }
            "login-user-not-found" => {
                "키에 연결된 사용자를 찾을 수 없습니다. 토스증권 웹에서 키를 새로 발급해 주세요."
            }
            "forbidden" => {
                "이 키에 필요한 권한이 없습니다. 토스증권 웹의 Open API 설정을 확인해 주세요."
            }
            "account-not-found" => "계좌를 찾을 수 없습니다. 다시 연결해 주세요.",
            "unsupported-account-type" => "종합매매 계좌만 사용할 수 있습니다.",
            "stock-not-found" => "토스증권에 없는 종목입니다.",
            "insufficient-buying-power" => {
                "주문 가능 금액이 부족합니다. 미국 주식은 달러가 필요하며 자동으로 환전되지 \
                 않습니다."
            }
            "insufficient-sellable-quantity" => "팔 수 있는 수량이 부족합니다.",
            "order-hours-closed" => {
                return match self.data.time("retryAfterAt") {
                    Some(at) => format!(
                        "지금은 주문할 수 없는 시간입니다. {} 이후에 주문할 수 있습니다.",
                        clock(at)
                    ),
                    None => "지금은 주문할 수 없는 시간입니다.".into(),
                };
            }
            "amount-order-outside-regular-hours" => {
                "금액 주문은 미국 정규장 시작부터 종료 1시간 전까지만 할 수 있습니다."
            }
            "fractional-quantity-outside-regular-hours" => {
                "소수점 수량은 미국 정규장 시작부터 종료 1시간 전까지만 주문할 수 있습니다."
            }
            "stock-restricted" => "지금 거래가 제한된 종목입니다.",
            "price-out-of-range" => "가격이 상한가와 하한가 사이를 벗어났습니다.",
            "order-type-not-allowed" => "지금은 이 주문 유형을 쓸 수 없습니다.",
            "prerequisite-required" => {
                "이 종목에 필요한 약관 동의나 교육이 끝나지 않았습니다. 토스증권 앱에서 이 \
                 종목의 구매 화면을 열어 등록을 마쳐 주세요."
            }
            "market-not-supported-for-stock" => "이 시장에서 거래할 수 없는 종목입니다.",
            "investor-exchange-not-integrated" => {
                "토스증권 앱의 거래소 설정이 통합(SOR)이어야 주문할 수 있습니다. 설정을 바꾼 \
                 뒤 다시 주문해 주세요."
            }
            "account-restricted" => "계좌가 거래 제한 상태입니다. 토스증권에 문의해 주세요.",
            "order-limit-exceeded" => "토스증권에 설정된 주문 한도를 넘었습니다.",
            "max-order-amount-exceeded" => "한 번에 30억 원까지만 주문할 수 있습니다.",
            "confirm-high-value-required" => {
                "1억 원 이상 주문입니다. 금액을 다시 확인하고 주문해 주세요."
            }
            "opposite-pending-order-exists" => {
                "같은 종목에 반대 방향의 미체결 주문이 있습니다. 취소되거나 체결된 뒤 다시 \
                 주문해 주세요."
            }
            "already-filled" => "이미 체결된 주문입니다.",
            "already-canceled" => "이미 취소된 주문입니다.",
            "already-modified" => "이미 정정된 주문입니다.",
            "already-rejected" => "이미 거부된 주문입니다.",
            "already-processing" => "이미 처리 중입니다. 잠시 후 다시 확인해 주세요.",
            "cancel-restricted" => "취소할 수 없는 주문입니다.",
            "order-not-found" => "토스증권에 없는 주문입니다.",
            "conditional-order-not-found" => "토스증권에 없는 조건주문입니다.",
            "strategy-not-found" => "토스증권에 없는 전략입니다.",
            "duplicate-conditional-order" => {
                "이 종목에는 이미 손절·익절 조건주문이 있습니다. 종목마다 하나만 등록할 수 \
                 있습니다."
            }
            "condition-already-met" => "현재가가 이미 조건을 충족합니다. 가격을 다시 정해 주세요.",
            "strategy-limit-exceeded" => "전략은 계좌마다 100개까지만 등록할 수 있습니다.",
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
            return format!(
                "호가 단위({})에 맞지 않는 가격입니다. 가까운 가격: {near}",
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
            "" => format!("토스증권이 요청을 거절했습니다 ({code})."),
            message => message.into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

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
}
