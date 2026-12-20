use std::{env, fs, process::Command};

const B64_TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

macro_rules! b64_pack {
    ($n:expr, $len:expr, [ $( [$shift:expr, $min_len:expr] ),* ]) => {
        [
            $(
                [b'=', B64_TABLE[($n >> $shift) & 63]][($len > $min_len) as usize] as char
            ),*
        ]
    };
}

#[inline(always)]
fn make_license_text(year_str: &str, owner: &str) -> String {
    format!(
        "MIT License\n\n\
Copyright (c) {year_str} {owner}\n\n\
Permission is hereby granted, free of charge, to any person obtaining a copy\n\
of this software and associated documentation files (the \"Software\"), to deal\n\
in the Software without restriction, including without limitation the rights\n\
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell\n\
copies of the Software, and to permit persons to whom the Software is\n\
furnished to do so, subject to the following conditions:\n\n\
The above copyright notice and this permission notice shall be included in all\n\
copies or substantial portions of the Software.\n\n\
THE SOFTWARE IS PROVIDED \"AS IS\", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR\n\
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,\n\
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE\n\
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER\n\
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,\n\
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE\n\
SOFTWARE.\n\n\
================================================================================\n\
CENTRAL LICENSE REGISTRY & COMMERCIAL/NDA BOUNDARY NOTICE:\n\
For the authoritative annual license registry, sovereign core IP exclusions,\n\
and commercial NDA terms, refer to:\n\
https://github.com/{owner}/licenses\n\
================================================================================\n"
    )
}

fn base64_encode(input: &[u8]) -> String {
    input
        .chunks(3)
        .flat_map(|c| {
            let b = [0, 1, 2].map(|i| c.get(i).copied().unwrap_or(0) as usize);
            b64_pack!((b[0] << 16) | (b[1] << 8) | b[2], c.len(), [[18, 0], [12, 0], [6, 1], [0, 2]])
        })
        .collect()
}

fn json_escape(s: &str) -> String {
    s.chars()
        .flat_map(|c| match c {
            '"' => vec!['\\', '"'],
            '\\' => vec!['\\', '\\'],
            '\n' => vec!['\\', 'n'],
            '\r' => vec!['\\', 'r'],
            '\t' => vec!['\\', 't'],
            other => vec![other],
        })
        .collect()
}

fn extract_json_str<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    text.find(&format!("\"{}\":", key))
        .map(|idx| text[idx + key.len() + 3..].trim_start())
        .filter(|rest| rest.starts_with('"'))
        .and_then(|rest| rest[1..].find('"').map(|end| &rest[1..1 + end]))
}

fn curl_request(method: &str, url: &str, token: &str, body: Option<&str>) -> String {
    let mut cmd = Command::new("curl");
    cmd.args([
        "-sS", "-X", method,
        "-H", &format!("Authorization: token {}", token),
        "-H", "Accept: application/vnd.github.v3+json",
        "-H", "User-Agent: Zero-Dependency-Rust-License-Sync",
    ]);
    body.into_iter().for_each(|b| {
        cmd.args(["-H", "Content-Type: application/json", "-d", b]);
    });
    String::from_utf8_lossy(&cmd.arg(url).output().expect("curl failed").stdout).into_owned()
}

fn main() {
    let (token, owner, dry_run, repos_json) = {
        let (token, owner, dry_run, year_out) = (
            env::var("GH_TOKEN").expect("GH_TOKEN not set"),
            env::var("OWNER").unwrap_or_else(|_| "The-Rich-Modern-Magician".to_string()),
            env::args().any(|a| a == "--dry-run"),
            Command::new("date").args(["-u", "+%Y"]).output().expect("date failed"),
        );
        let current_year = String::from_utf8_lossy(&year_out.stdout).trim().to_string();
        (!dry_run).then(|| {
            fs::write(format!("MIT-{}.txt", current_year), make_license_text(&current_year, &owner))
                .expect("Failed to write central MIT file");
        });
        (
            token.clone(),
            owner.clone(),
            dry_run,
            curl_request("GET", &format!("https://api.github.com/users/{}/repos?per_page=100", owner), &token, None),
        )
    };

    repos_json
        .match_indices("\"created_at\":")
        .filter_map(|(anchor, _)| {
            let chunk = &repos_json[repos_json[..anchor].rfind('{').unwrap_or(0)
                ..repos_json[anchor..]
                    .find(",\"permissions\":")
                    .or_else(|| repos_json[anchor..].find("},{\"id\":"))
                    .map_or(repos_json.len(), |i| anchor + i)];

            let years = ["created_at", "pushed_at"]
                .map(|k| extract_json_str(chunk, k).and_then(|s| s.get(..4)));

            extract_json_str(chunk, "name")
                .filter(|&n| {
                    n != "licenses"
                        && !chunk
                            .find("\"fork\":")
                            .map(|i| chunk[i + 7..].trim_start().starts_with("true"))
                            .unwrap_or(false)
                })
                .and_then(|n| Some((n, years[0]?, years[1].unwrap_or(years[0]?))))
        })
        .map(|(name, c_year, p_year)| {
            (
                name,
                [format!("{}-{}", c_year, p_year), c_year.to_string()][(c_year == p_year) as usize]
                    .clone(),
                format!("https://api.github.com/repos/{}/{}/contents/LICENSE", owner, name),
            )
        })
        .for_each(|(name, year_label, lic_url)| {
            dry_run
                .then(|| println!("[DRY-RUN] {} -> MIT-{}", name, year_label))
                .unwrap_or_else(|| {
                    curl_request(
                        "PUT",
                        &lic_url,
                        &token,
                        Some(&format!(
                            "{{\"message\":\"chore(license): auto-sync MIT-{} via Branchless Rust\",\"content\":\"{}\"{}}}",
                            json_escape(&year_label),
                            base64_encode(make_license_text(&year_label, &owner).as_bytes()),
                            extract_json_str(&curl_request("GET", &lic_url, &token, None), "sha")
                                .map(|s| format!(",\"sha\":\"{}\"", json_escape(s)))
                                .unwrap_or_default()
                        )),
                    )
                    .contains("\"commit\"")
                    .then(|| println!("Synced {} -> MIT-{}", name, year_label));
                });
        });
}
