use futures_util::{SinkExt, StreamExt};
use tokio_tungstenite::{connect_async, tungstenite::client::IntoClientRequest, tungstenite::Message};
use uuid::Uuid;

const TRUSTED_CLIENT_TOKEN: &str = "6A5AA1D4EAFF4E9FB37E23D68491D6F4";
const CHROMIUM_FULL_VERSION: &str = "143.0.3650.75";

fn escape_xml(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

pub async fn synthesize(
    text: &str,
    voice: &str,
    rate: &str,
) -> Result<Vec<u8>, Box<dyn std::error::Error + Send + Sync>> {
    let conn_id = Uuid::new_v4().simple().to_string();
    let sec_ms_gec = crate::drm::generate_sec_ms_gec_v2();
    let url = format!(
        "wss://speech.platform.bing.com/consumer/speech/synthesize/readaloud/edge/v1\
         ?TrustedClientToken={TRUSTED_CLIENT_TOKEN}\
         &Sec-MS-GEC={sec_ms_gec}\
         &Sec-MS-GEC-Version=2-{CHROMIUM_FULL_VERSION}\
         &ConnectionId={conn_id}"
    );

    let mut req = url.into_client_request()?;
    let headers = req.headers_mut();
    headers.insert("Pragma", "no-cache".parse()?);
    headers.insert("Cache-Control", "no-cache".parse()?);
    headers.insert(
        "Origin",
        "chrome-extension://jdiccldimpdaibmpdkjnbmckianbfold".parse()?,
    );
    headers.insert(
        "User-Agent",
        format!(
            "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 \
             (KHTML, like Gecko) Chrome/143.0.0.0 Safari/537.36 Edg/143.0.0.0"
        )
        .parse()?,
    );
    let muid = Uuid::new_v4().simple().to_string().to_uppercase();
    headers.insert("Cookie", format!("muid={muid};").parse()?);

    let (mut ws, _) = connect_async(req).await?;

    let config_msg = "Content-Type:application/json; charset=utf-8\r\n\
         Path:speech.config\r\n\r\n\
         {\"context\":{\"synthesis\":{\"audio\":{\"metadataoptions\":{\
         \"sentenceBoundaryEnabled\":\"false\",\"wordBoundaryEnabled\":\"false\"},\
         \"outputFormat\":\"audio-24khz-48kbitrate-mono-mp3\"}}}}";
    ws.send(Message::Text(config_msg.into())).await?;

    let req_id = Uuid::new_v4().simple().to_string();
    let escaped = escape_xml(text);
    let ssml_msg = format!(
        "X-RequestId:{req_id}\r\n\
         Content-Type:application/ssml+xml\r\n\
         Path:ssml\r\n\r\n\
         <speak version='1.0' xmlns='http://www.w3.org/2001/10/synthesis' xml:lang='en-US'>\
         <voice name='{voice}'><prosody pitch='+0Hz' rate='{rate}' volume='+0%'>{escaped}</prosody></voice>\
         </speak>"
    );
    ws.send(Message::Text(ssml_msg.into())).await?;

    let mut audio = Vec::new();
    while let Some(msg) = ws.next().await {
        match msg? {
            Message::Binary(data) => {
                if data.len() >= 2 {
                    let header_len = u16::from_be_bytes([data[0], data[1]]) as usize;
                    let audio_start = 2 + header_len;
                    if audio_start < data.len() {
                        let header = std::str::from_utf8(&data[2..audio_start]).unwrap_or("");
                        if header.contains("Path:audio") {
                            audio.extend_from_slice(&data[audio_start..]);
                        }
                    }
                }
            }
            Message::Text(txt) => {
                if txt.contains("Path:turn.end") {
                    break;
                }
            }
            Message::Close(_) => break,
            _ => {}
        }
    }

    Ok(audio)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_synthesize() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let res = rt.block_on(synthesize("你好，测试语音合成。", "zh-CN-XiaoxiaoNeural", "+0%"));
        match &res {
            Ok(bytes) => println!("OK: {} bytes", bytes.len()),
            Err(e) => println!("ERR: {e:?}"),
        }
        assert!(res.is_ok());
    }
}
