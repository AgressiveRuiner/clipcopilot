//! Две готовые команды для приложения HTTP Shortcuts на Android.
//!
//! Сам Android, как и iPhone, не даёт программам читать буфер в фоне. HTTP Shortcuts открывается
//! на миг по нажатию, поэтому может и прочитать буфер, и записать в него.

use serde_json::json;
use textcopilot::i18n::Ui;

/// Версия формата, с которой приложение начиная с 4.0 умеет обновлять старые данные само.
const FORMAT: u32 = 90;

// Номера постоянные: повторная загрузка обновляет команды, а не добавляет вторые такие же.
const CATEGORY: &str = "5b1f3a50-6d0f-4c0e-9a5e-0c11bc0b1101";
const TO_COMPUTER: &str = "5b1f3a50-6d0f-4c0e-9a5e-0c11bc0b1102";
const FROM_COMPUTER: &str = "5b1f3a50-6d0f-4c0e-9a5e-0c11bc0b1103";
const CLIPBOARD: &str = "5b1f3a50-6d0f-4c0e-9a5e-0c11bc0b1104";

/// Файл для импорта. `address` — адрес обмена вместе с ключом.
pub fn shortcuts(address: &str, ui: Ui) -> String {
    let language = json!([{ "key": "Accept-Language", "value": ui.code() }]);
    json!({
        "version": FORMAT,
        "compatibilityVersion": FORMAT,
        "categories": [{
            "id": CATEGORY,
            "name": "ClipCopilot",
            "layoutType": "linear_list",
            "shortcuts": [
                {
                    "id": TO_COMPUTER,
                    "name": ui.pick("На компьютер", "To computer", "Pe calculator"),
                    "iconName": "flat_color_upload",
                    "method": "POST",
                    "url": address,
                    "headers": language,
                    "requestBodyType": "custom_text",
                    "contentType": "text/plain; charset=utf-8",
                    "bodyContent": format!("{{{{{CLIPBOARD}}}}}"),
                    "quickSettingsTileShortcut": true,
                    // Скопированное не должно оставаться в истории приложения.
                    "excludeFromHistory": true,
                    // Ответ программы, в том числе причина отказа, показывается всплывающей строкой.
                    "responseHandling": { "uiType": "toast", "successOutput": "response", "failureOutput": "detailed" },
                },
                {
                    "id": FROM_COMPUTER,
                    "name": ui.pick("С компьютера", "From computer", "De pe calculator"),
                    "iconName": "flat_color_download",
                    "method": "GET",
                    "url": address,
                    "headers": language,
                    "codeOnSuccess": "copyToClipboard(response.body);",
                    "quickSettingsTileShortcut": true,
                    "excludeFromHistory": true,
                    "responseHandling": {
                        "uiType": "toast",
                        "successOutput": "message",
                        "successMessage": ui.pick("Скопировано с компьютера", "Copied from the computer", "Copiat de pe calculator"),
                        "failureOutput": "detailed",
                    },
                },
            ],
        }],
        // Значение берётся из буфера, а если текстом поделились из другой программы, то из него.
        "variables": [{ "id": CLIPBOARD, "key": "clipcopilot", "type": "clipboard", "isShareText": true }],
    })
    .to_string()
}
