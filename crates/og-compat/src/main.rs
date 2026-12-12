use og_compat::harness::{Endpoint, JavaLtServer, load_fixtures};
use og_compat::{CompatReport, JavaMatch, compare_java_match_lists};
use std::path::PathBuf;
use std::process::ExitCode;

const USAGE: &str = "Usage:\n  og-compat check    --rust-url URL --language en-US (--input FILE | --text TEXT)\n  og-compat compare  --rust-url URL (--java-url URL | --java-lt JAR [--java-port N]) --language en-US (--input FILE | --text TEXT)\n  og-compat fixtures --rust-url URL [--java-url URL | --java-lt JAR [--java-port N]] [--fixtures-dir fixtures]\n  og-compat record   --rust-url URL [--fixtures-dir fixtures]";

const KNOWN_FLAGS: &[&str] = &[
    "rust-url",
    "java-url",
    "java-lt",
    "java-port",
    "language",
    "input",
    "text",
    "fixtures-dir",
];

struct Args(std::collections::HashMap<String, String>);

impl Args {
    fn parse() -> Result<Option<Self>, String> {
        let mut argv = std::env::args().skip(1);
        let Some(sub) = argv.next() else {
            return Ok(None);
        };
        if sub == "-h" || sub == "--help" {
            return Ok(None);
        }
        let rest: Vec<String> = argv.collect();
        if rest.iter().any(|a| a == "-h" || a == "--help") {
            return Ok(None);
        }
        let mut map = std::collections::HashMap::new();
        map.insert("subcommand".to_string(), sub);
        let mut iter = rest.into_iter();
        while let Some(flag) = iter.next() {
            if !flag.starts_with("--") {
                return Err(format!("unexpected argument '{flag}'"));
            }
            let name = flag.trim_start_matches('-');
            if !KNOWN_FLAGS.contains(&name) {
                return Err(format!("unknown flag '{flag}'"));
            }
            let value = iter
                .next()
                .ok_or_else(|| format!("missing value for {flag}"))?;
            if value.starts_with("--") {
                return Err(format!("missing value for {flag}"));
            }
            map.insert(name.to_string(), value);
        }
        Ok(Some(Args(map)))
    }

    fn get(&self, name: &str) -> Result<&str, String> {
        self.0
            .get(name)
            .map(|s| s.as_str())
            .ok_or_else(|| format!("missing --{name}"))
    }

    fn opt(&self, name: &str) -> Option<&str> {
        self.0.get(name).map(|s| s.as_str())
    }
}

enum Side {
    Rust(Endpoint),
    Java(Endpoint),
    JavaServer(JavaLtServer),
}

impl Side {
    fn endpoint(&self) -> &Endpoint {
        match self {
            Side::Rust(endpoint) | Side::Java(endpoint) => endpoint,
            Side::JavaServer(server) => &server.endpoint,
        }
    }

    fn expected_side(&self) -> &'static str {
        match self {
            Side::Rust(_) => "rust",
            Side::Java(_) | Side::JavaServer(_) => "java",
        }
    }
}

fn java_side(args: &Args) -> Result<Option<Side>, String> {
    if let Some(url) = args.opt("java-url") {
        return Ok(Some(Side::Java(Endpoint::parse(url)?)));
    }
    if let Some(jar) = args.opt("java-lt") {
        let port: u16 = args
            .opt("java-port")
            .and_then(|p| p.parse().ok())
            .unwrap_or(8082);
        return Ok(Some(Side::JavaServer(JavaLtServer::spawn(
            &PathBuf::from(jar),
            port,
        )?)));
    }
    Ok(None)
}

fn main() -> ExitCode {
    let args = match Args::parse() {
        Ok(Some(args)) => args,
        Ok(None) => {
            println!("{USAGE}");
            return ExitCode::SUCCESS;
        }
        Err(e) => {
            eprintln!("error: {e}");
            eprintln!("{USAGE}");
            return ExitCode::FAILURE;
        }
    };
    let result = match args.get("subcommand").unwrap() {
        "check" => cmd_check(&args),
        "compare" => cmd_compare(&args),
        "fixtures" => cmd_fixtures(&args),
        "record" => cmd_record(&args),
        other => Err(format!("unknown subcommand '{other}'")),
    };
    match result {
        Ok(all_passed) => {
            if all_passed {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            }
        }
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}

fn cmd_check(args: &Args) -> Result<bool, String> {
    let endpoint = Endpoint::parse(args.get("rust-url")?)?;
    let language = args.get("language")?;
    let input = read_input(args)?;
    let json = endpoint.check(language, &input)?;
    let matches = og_compat::harness::parse_matches(&json)?;
    println!("{} matches for language {language}:", matches.len());
    for m in &matches {
        println!(
            "  {} @ {}..{} ({}): {}",
            m.rule_id,
            m.offset,
            m.offset + m.length,
            m.category,
            m.message
        );
    }
    Ok(true)
}

fn cmd_compare(args: &Args) -> Result<bool, String> {
    let rust = Endpoint::parse(args.get("rust-url")?)?;
    let language = args.get("language")?.to_string();
    let input = read_input(args)?;

    let rust_json = rust.check(&language, &input)?;
    let rust_matches = og_compat::harness::parse_matches(&rust_json)?;

    let Some(java_side) = java_side(args)? else {
        return Err("compare needs --java-url or --java-lt".to_string());
    };
    let java_json = java_side.endpoint().check(&language, &input)?;
    let java_matches = og_compat::harness::parse_matches(&java_json)?;

    let report = CompatReport::new(compare_java_match_lists(&rust_matches, &java_matches));
    print!("{}", report.format_report());
    Ok(report.all_passed())
}

fn cmd_fixtures(args: &Args) -> Result<bool, String> {
    let rust = Endpoint::parse(args.get("rust-url")?)?;
    let root = PathBuf::from(args.opt("fixtures-dir").unwrap_or("fixtures"));
    let side = match java_side(args)? {
        Some(side) => side,
        None => Side::Rust(rust),
    };
    let expected_side = side.expected_side();

    let fixtures = load_fixtures(&root);
    if fixtures.is_empty() {
        return Err(format!("no fixtures found under {}", root.display()));
    }

    let mut all_passed = true;
    for fixture in &fixtures {
        let language = fixture.language();
        let live = side.endpoint().check(&language, &fixture.input)?;
        let live_matches = og_compat::harness::parse_matches(&live)?;
        let expected_path = fixture.expected_path(expected_side);
        let expected_json = std::fs::read_to_string(&expected_path)
            .map_err(|e| format!("missing golden file {}: {}", expected_path.display(), e))?;
        let expected: Vec<JavaMatch> = og_compat::harness::parse_matches(&expected_json)?;
        let report = CompatReport::new(compare_java_match_lists(&live_matches, &expected));
        let name = fixture.input_file.display();
        if report.all_passed() {
            println!("PASS: {name}");
        } else {
            all_passed = false;
            println!(
                "{}",
                report
                    .format_report()
                    .replace("Compatibility Report", &format!("FAIL: {name}"))
            );
        }
    }
    Ok(all_passed)
}

fn cmd_record(args: &Args) -> Result<bool, String> {
    let rust = Endpoint::parse(args.get("rust-url")?)?;
    let root = PathBuf::from(args.opt("fixtures-dir").unwrap_or("fixtures"));
    let fixtures = load_fixtures(&root);
    if fixtures.is_empty() {
        return Err(format!("no fixtures found under {}", root.display()));
    }
    for fixture in &fixtures {
        let json = rust.check(&fixture.language(), &fixture.input)?;
        let value: serde_json::Value =
            serde_json::from_str(&json).map_err(|e| format!("server response not JSON: {}", e))?;
        let matches = value
            .get("matches")
            .cloned()
            .ok_or("server response missing 'matches'")?;
        let body = serde_json::json!({ "matches": matches });
        let path = fixture.expected_path("rust");
        std::fs::write(&path, serde_json::to_string_pretty(&body).unwrap())
            .map_err(|e| format!("write {}: {}", path.display(), e))?;
        let count = matches.as_array().map(Vec::len).unwrap_or(0);
        println!("recorded {} ({} matches)", path.display(), count);
    }
    Ok(true)
}

fn read_input(args: &Args) -> Result<String, String> {
    match (args.opt("input"), args.opt("text")) {
        (Some(path), _) => {
            std::fs::read_to_string(path).map_err(|e| format!("read {}: {}", path, e))
        }
        (None, Some(text)) => Ok(text.to_string()),
        (None, None) => Err("missing --input FILE (or --text)".to_string()),
    }
}
