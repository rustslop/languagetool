use crate::compare::JavaMatch;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

#[derive(Debug, Clone)]
pub struct Endpoint {
    pub host: String,
    pub port: u16,
}

impl Endpoint {
    pub fn parse(url: &str) -> Result<Self, String> {
        if url
            .get(..8)
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case("https://"))
        {
            return Err(format!(
                "invalid endpoint '{url}': https:// is not supported (plain HTTP localhost only)"
            ));
        }
        let rest = url.strip_prefix("http://").unwrap_or(url);
        let rest = rest.strip_suffix('/').unwrap_or(rest);
        let (host, port) = rest
            .rsplit_once(':')
            .ok_or_else(|| format!("invalid endpoint '{url}': expected host:port"))?;
        let port: u16 = port
            .parse()
            .map_err(|_| format!("invalid port in '{url}'"))?;
        Ok(Endpoint {
            host: host.to_string(),
            port,
        })
    }

    pub fn wait_ready(&self, timeout: Duration) -> Result<(), String> {
        let deadline = Instant::now() + timeout;
        loop {
            if TcpStream::connect((self.host.as_str(), self.port)).is_ok() {
                return Ok(());
            }
            if Instant::now() >= deadline {
                return Err(format!(
                    "endpoint {}:{} not reachable within {:?}",
                    self.host, self.port, timeout
                ));
            }
            std::thread::sleep(Duration::from_millis(200));
        }
    }

    pub fn check(&self, language: &str, text: &str) -> Result<String, String> {
        let path = format!(
            "/v2/check?language={}&text={}",
            percent_encode(language),
            percent_encode(text)
        );
        self.get(&path)
    }

    fn get(&self, path: &str) -> Result<String, String> {
        let mut stream = TcpStream::connect((self.host.as_str(), self.port))
            .map_err(|e| format!("connect {}:{}: {}", self.host, self.port, e))?;
        stream
            .set_read_timeout(Some(Duration::from_secs(30)))
            .map_err(|e| format!("set_read_timeout: {}", e))?;
        let request = format!(
            "GET {} HTTP/1.1\r\nHost: {}:{}\r\nConnection: close\r\nAccept: application/json\r\n\r\n",
            path, self.host, self.port
        );
        stream
            .write_all(request.as_bytes())
            .map_err(|e| format!("write: {}", e))?;
        let mut raw = Vec::new();
        stream
            .read_to_end(&mut raw)
            .map_err(|e| format!("read: {}", e))?;
        parse_http_response(&raw)
    }
}

fn find_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || haystack.len() < needle.len() {
        return None;
    }
    haystack.windows(needle.len()).position(|w| w == needle)
}

fn parse_http_response(raw: &[u8]) -> Result<String, String> {
    let idx = find_subslice(raw, b"\r\n\r\n")
        .ok_or_else(|| "malformed HTTP response (no header/body separator)".to_string())?;
    let headers = &raw[..idx];
    let body = &raw[idx + 4..];
    let headers_text = String::from_utf8_lossy(headers);
    let status_line = headers_text.lines().next().unwrap_or_default();
    let status: u16 = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|token| token.parse().ok())
        .ok_or_else(|| format!("malformed HTTP status line: {status_line:?}"))?;
    let chunked = headers_text.lines().any(|line| {
        let lower = line.to_ascii_lowercase();
        lower.starts_with("transfer-encoding:") && lower.contains("chunked")
    });
    let decoded: Vec<u8> = if chunked {
        decode_chunked(body)?
    } else {
        body.to_vec()
    };
    if !(200..300).contains(&status) {
        let snippet: String = String::from_utf8_lossy(&decoded)
            .chars()
            .take(500)
            .collect();
        return Err(format!("HTTP {status}: {snippet}"));
    }
    Ok(String::from_utf8_lossy(&decoded).into_owned())
}

fn decode_chunked(body: &[u8]) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let mut rest = body;
    loop {
        let Some(line_end) = find_subslice(rest, b"\r\n") else {
            return Err("malformed chunked body (missing chunk size line)".to_string());
        };
        let size_line = &rest[..line_end];
        let size_bytes = size_line.split(|b| *b == b';').next().unwrap_or_default();
        let size_text = std::str::from_utf8(size_bytes)
            .map_err(|_| "malformed chunk size (not UTF-8)".to_string())?
            .trim();
        let size = usize::from_str_radix(size_text, 16)
            .map_err(|_| format!("malformed chunk size: {size_text:?}"))?;
        let Some(after_size) = line_end.checked_add(2) else {
            return Err("malformed chunked body (chunk size overflow)".to_string());
        };
        rest = rest
            .get(after_size..)
            .ok_or_else(|| "malformed chunked body (truncated chunk)".to_string())?;
        if size == 0 {
            break;
        }
        let Some(needed) = size.checked_add(2) else {
            return Err("malformed chunked body (chunk size overflow)".to_string());
        };
        if rest.len() < needed {
            return Err("malformed chunked body (truncated chunk)".to_string());
        }
        if &rest[size..needed] != b"\r\n" {
            return Err("malformed chunked body (missing CRLF after chunk)".to_string());
        }
        out.extend_from_slice(&rest[..size]);
        rest = &rest[needed..];
    }
    Ok(out)
}

fn percent_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            _ => out.push_str(&format!("%{:02X}", b)),
        }
    }
    out
}

pub struct JavaLtServer {
    child: Child,
    pub endpoint: Endpoint,
}

impl JavaLtServer {
    pub fn spawn(jar: &Path, port: u16) -> Result<Self, String> {
        let mut child = Command::new("java")
            .arg("-cp")
            .arg(jar)
            .arg("org.languagetool.server.HTTPServer")
            .arg("--port")
            .arg(port.to_string())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("failed to spawn java (is java installed?): {}", e))?;
        let endpoint = Endpoint {
            host: "127.0.0.1".to_string(),
            port,
        };
        let timeout = Duration::from_secs(60);
        let deadline = Instant::now() + timeout;
        let ready: Result<(), String> = loop {
            match child.try_wait() {
                Ok(Some(status)) => {
                    break Err(format!(
                        "java exited early with {status} before becoming ready on {}:{}",
                        endpoint.host, endpoint.port
                    ));
                }
                Ok(None) => {}
                Err(e) => {
                    break Err(format!("failed to poll java process: {e}"));
                }
            }
            if TcpStream::connect((endpoint.host.as_str(), endpoint.port)).is_ok() {
                break Ok(());
            }
            if Instant::now() >= deadline {
                break Err(format!(
                    "endpoint {}:{} not reachable within {:?}",
                    endpoint.host, endpoint.port, timeout
                ));
            }
            std::thread::sleep(Duration::from_millis(200));
        };
        if let Err(e) = ready {
            let _ = child.kill();
            let _ = child.wait();
            return Err(e);
        }
        Ok(Self { child, endpoint })
    }
}

impl Drop for JavaLtServer {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

pub fn parse_matches(json: &str) -> Result<Vec<JavaMatch>, String> {
    let value: serde_json::Value =
        serde_json::from_str(json).map_err(|e| format!("invalid JSON: {}", e))?;
    let arr = value
        .get("matches")
        .and_then(|m| m.as_array())
        .ok_or_else(|| "JSON missing 'matches' array".to_string())?;
    Ok(arr
        .iter()
        .filter_map(|m| {
            let rule = m.get("rule")?;
            Some(JavaMatch {
                rule_id: rule.get("id")?.as_str()?.to_string(),
                message: m
                    .get("message")
                    .and_then(|v| v.as_str())
                    .unwrap_or_default()
                    .to_string(),
                offset: m.get("offset")?.as_u64()? as usize,
                length: m.get("length")?.as_u64()? as usize,
                replacements: m
                    .get("replacements")
                    .and_then(|r| r.as_array())
                    .map(|arr| {
                        arr.iter()
                            .filter_map(|v| v.get("value")?.as_str().map(String::from))
                            .collect()
                    })
                    .unwrap_or_default(),
                category: rule
                    .get("category")
                    .and_then(|c| c.get("id"))
                    .and_then(|v| v.as_str())
                    .unwrap_or_default()
                    .to_string(),
                issue_type: rule
                    .get("issueType")
                    .or_else(|| rule.get("issue_type"))
                    .and_then(|v| v.as_str())
                    .unwrap_or_default()
                    .to_string(),
            })
        })
        .collect())
}

#[derive(Debug, Clone)]
pub struct Fixture {
    pub dir: PathBuf,
    pub input: String,
    pub input_file: PathBuf,
}

impl Fixture {
    pub fn expected_path(&self, side: &str) -> PathBuf {
        let mut name = self
            .input_file
            .file_stem()
            .unwrap_or_default()
            .to_os_string();
        name.push(format!(".expected_{side}.json"));
        self.dir.join(name)
    }

    pub fn language(&self) -> String {
        self.dir
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .to_string()
    }
}

pub fn load_fixtures(root: &Path) -> Vec<Fixture> {
    let mut fixtures = Vec::new();
    let Ok(langs) = std::fs::read_dir(root) else {
        return fixtures;
    };
    for lang_dir in langs.flatten() {
        let dir = lang_dir.path();
        if !dir.is_dir() {
            continue;
        }
        let Ok(files) = std::fs::read_dir(&dir) else {
            continue;
        };
        for file in files.flatten() {
            let path = file.path();
            if path.extension().is_none_or(|e| e != "txt") {
                continue;
            }
            if let Ok(input) = std::fs::read_to_string(&path) {
                fixtures.push(Fixture {
                    dir: dir.clone(),
                    input,
                    input_file: path,
                });
            }
        }
    }
    fixtures.sort_by(|a, b| a.input_file.cmp(&b.input_file));
    fixtures
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn endpoint_parsing() {
        let e = Endpoint::parse("http://127.0.0.1:8081").unwrap();
        assert_eq!((e.host.as_str(), e.port), ("127.0.0.1", 8081));
        let e = Endpoint::parse("localhost:1234/").unwrap();
        assert_eq!((e.host.as_str(), e.port), ("localhost", 1234));
        assert!(Endpoint::parse("no-port").is_err());
        assert!(Endpoint::parse("https://127.0.0.1:8081").is_err());
        assert!(Endpoint::parse("HTTPS://127.0.0.1:8081").is_err());
        assert!(Endpoint::parse("Https://127.0.0.1:8081").is_err());
    }

    #[test]
    fn percent_encoding() {
        assert_eq!(percent_encode("a b&c=d"), "a%20b%26c%3Dd");
        assert_eq!(percent_encode("Word++word."), "Word%2B%2Bword.");
    }

    #[test]
    fn http_response_parsing_reads_status_and_body() {
        let raw = b"HTTP/1.1 200 OK\r\nContent-Type: json\r\n\r\n{\"matches\": []}";
        assert_eq!(parse_http_response(raw).unwrap(), "{\"matches\": []}");
        let raw = b"HTTP/1.1 400 Bad Request\r\n\r\n{\"error\":\"nope\"}";
        let err = parse_http_response(raw).unwrap_err();
        assert!(err.contains("400"), "{err}");
        assert!(err.contains("nope"), "{err}");
        assert!(parse_http_response(b"garbage").is_err());
    }

    #[test]
    fn http_response_decodes_chunked_body() {
        let raw = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n5\r\nhello\r\n5\r\n worl\r\n1\r\nd\r\n0\r\n\r\n";
        assert_eq!(parse_http_response(raw).unwrap(), "hello world");
    }

    #[test]
    fn http_response_decodes_multibyte_char_split_across_chunks() {
        let mut raw = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n".to_vec();
        raw.extend_from_slice(b"1\r\n\xc3\r\n1\r\n\xa9\r\n0\r\n\r\n");
        assert_eq!(parse_http_response(&raw).unwrap(), "\u{e9}");
    }

    #[test]
    fn http_response_rejects_oversized_chunk_size_without_panicking() {
        let raw = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\nffffffffffffffff\r\nxxxx\r\n0\r\n\r\n";
        assert!(parse_http_response(raw).is_err());
    }

    #[test]
    fn parse_matches_extracts_lt_fields() {
        let json = r#"{"matches":[{
            "rule": {"id": "R1", "category": {"id": "GRAMMAR"}, "issueType": "grammar"},
            "message": "msg",
            "offset": 3, "length": 4,
            "replacements": [{"value": "fix"}]
        }]}"#;
        let matches = parse_matches(json).unwrap();
        assert_eq!(matches.len(), 1);
        assert_eq!(matches[0].rule_id, "R1");
        assert_eq!(matches[0].category, "GRAMMAR");
        assert_eq!(matches[0].issue_type, "grammar");
        assert_eq!(matches[0].replacements, vec!["fix".to_string()]);
    }

    #[test]
    fn parse_matches_defaults_missing_optional_strings() {
        let json = r#"{"matches":[{
            "rule": {"id": "R1"},
            "offset": 3, "length": 4
        }]}"#;
        let matches = parse_matches(json).unwrap();
        assert_eq!(matches.len(), 1);
        assert_eq!(matches[0].rule_id, "R1");
        assert_eq!(matches[0].message, "");
        assert_eq!(matches[0].category, "");
        assert_eq!(matches[0].issue_type, "");
    }

    #[test]
    fn parse_matches_empty() {
        assert!(parse_matches(r#"{"matches":[]}"#).unwrap().is_empty());
        assert!(parse_matches("{}").is_err());
    }

    #[test]
    fn fixture_discovery_and_paths() {
        let root = std::env::temp_dir().join("og_compat_fixture_test");
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("en")).unwrap();
        std::fs::write(root.join("en/common_errors.txt"), "Their is a problem.").unwrap();
        let fixtures = load_fixtures(&root);
        assert_eq!(fixtures.len(), 1);
        let f = &fixtures[0];
        assert_eq!(f.language(), "en");
        assert_eq!(
            f.expected_path("rust"),
            root.join("en/common_errors.expected_rust.json")
        );
        let _ = std::fs::remove_dir_all(&root);
    }
}
