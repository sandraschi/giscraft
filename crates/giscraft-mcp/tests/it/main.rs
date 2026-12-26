//! The built program as an agent's host starts it.
use serde_json::{json, Value};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

type Res<T> = Result<T, Box<dyn std::error::Error>>;
type Done = Res<()>;

const READ: &str = "--automation-read-root";
const WRITE: &str = "--automation-write-root";

struct Place(PathBuf);

impl Place {
    fn new(tag: &str) -> Res<Self> {
        let base = std::env::temp_dir().join(format!("gis-agent-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        for d in ["read", "write", "secret", "home"] {
            std::fs::create_dir_all(base.join(d))?;
        }
        Ok(Self(base))
    }
    fn at(&self, p: &str) -> String {
        self.0.join(p).display().to_string()
    }
    /// Send `asks`; returns whether it ended well and the answers.
    fn run(&self, args: &[&str], asks: &[Value]) -> Res<(bool, Vec<Value>)> {
        let mut child = Command::new(env!("CARGO_BIN_EXE_giscraft-mcp"))
            .arg("mcp")
            .args(args)
            .env("GISCRAFT_HOME", self.0.join("home"))
            .env_remove("GISCRAFT_DB")
            .current_dir(&self.0)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let mut stdin = child.stdin.take().ok_or("no stdin")?;
        for a in asks {
            // A program that refused may be gone already.
            let _ = writeln!(stdin, "{a}");
        }
        drop(stdin);
        let out = child.wait_with_output()?;
        let said = String::from_utf8(out.stdout)?;
        let answers = said
            .lines()
            .map(serde_json::from_str)
            .collect::<Result<_, _>>()?;
        Ok((out.status.success(), answers))
    }
    fn tool(&self, name: &str, arguments: Value) -> Res<Value> {
        let ask = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
            "params": {"name": name, "arguments": arguments}});
        let (_, said) = self.run(&[READ, &self.at("read"), WRITE, &self.at("write")], &[ask])?;
        Ok(first(&said)["result"].clone())
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The first answer; null when there is none.
fn first(said: &[Value]) -> Value {
    said.first().cloned().unwrap_or_default()
}

fn hello() -> Value {
    json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {}})
}

/// Windows PowerShell 5.1 puts a byte-order mark before the first line it pipes.
#[test]
fn a_byte_order_mark_before_the_first_message_is_accepted() -> Done {
    let p = Place::new("bom")?;
    let mut child = Command::new(env!("CARGO_BIN_EXE_giscraft-mcp"))
        .args(["mcp", READ, &p.at("read"), WRITE, &p.at("write")])
        .env("GISCRAFT_HOME", p.0.join("home"))
        .env_remove("GISCRAFT_DB")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let mut stdin = child.stdin.take().ok_or("no stdin")?;
    writeln!(stdin, "\u{feff}{}", hello())?;
    drop(stdin);
    let said: Value = serde_json::from_slice(&child.wait_with_output()?.stdout)?;
    assert!(said["result"].is_object(), "{said}");
    Ok(())
}

#[test]
fn an_agent_starts_only_with_both_folders() -> Done {
    let p = Place::new("start")?;
    let (read, write, gone) = (p.at("read"), p.at("write"), p.at("gone"));
    for args in [
        &[][..],
        &[READ, &read],
        &[WRITE, &write],
        &[READ, &gone, WRITE, &write],
        &[READ, &read, WRITE, &gone],
    ] {
        let (ok, said) = p.run(args, &[hello()])?;
        assert!(!ok && said.is_empty(), "{args:?} started: {said:?}");
    }
    let (ok, said) = p.run(&[READ, &read, WRITE, &write], &[hello()])?;
    assert!(ok && first(&said)["result"].is_object(), "{said:?}");
    Ok(())
}

#[test]
fn tools_refuse_files_outside_and_say_so() -> Done {
    let p = Place::new("tools")?;
    for d in ["read", "secret"] {
        std::fs::write(p.0.join(d).join("a.csv"), "name,lat,lng\nA,48.2,16.3\n")?;
    }
    let ok = p.tool("layer.import", json!({"path": p.at("read/a.csv")}))?;
    assert_ne!(ok["isError"], true, "{ok}");
    let no = p.tool("layer.import", json!({"path": p.at("secret/a.csv")}))?;
    assert_eq!(no["isError"], true, "{no}");
    let png = p.tool(
        "export.png",
        json!({"tiles": false, "width": 64, "height": 64}),
    )?;
    assert_ne!(png["isError"], true, "{png}");
    let written = |d: &Path| std::fs::read_dir(d).map_or(0, |files| files.count());
    assert_eq!(written(&p.0.join("write")), 1);
    assert_eq!(written(&p.0.join("read")), 1);
    // The project nobody named is GISCraft's own.
    assert!(p.0.join("home/projects/giscraft.db").is_file());
    Ok(())
}

/// The app may have any project open; the agent still stays in its folders.
#[test]
fn the_project_open_in_the_app_must_be_allowed_too() -> Done {
    use std::io::{BufRead, BufReader};
    let p = Place::new("app")?;
    for (dir, allowed) in [("write", true), ("secret", false)] {
        let listener = std::net::TcpListener::bind("127.0.0.1:0")?;
        let port = listener.local_addr()?.port().to_string();
        let db = p.at(&format!("{dir}/open.db"));
        let reply = json!({"id": null, "ok": true, "result": {"db": db}});
        std::thread::spawn(move || {
            for mut s in listener.incoming().flatten() {
                let Ok(copy) = s.try_clone() else { continue };
                for _ in BufReader::new(copy).lines() {
                    let _ = writeln!(s, "{reply}");
                }
            }
        });
        let ask = |name: &str| {
            json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
                "params": {"name": name, "arguments": {}}})
        };
        let (_, said) = p.run(
            &[
                READ,
                &p.at("read"),
                WRITE,
                &p.at("write"),
                "--connect",
                &port,
            ],
            &[ask("layer.list"), ask("task.list")],
        )?;
        for a in &said {
            let refused = a["result"]["isError"] == true;
            assert_eq!(refused, !allowed, "{dir}: {a}");
        }
        assert_eq!(said.len(), 2);
        // A tool the app does not know works on the app's project.
        assert_eq!(p.0.join(dir).join("open.db").is_file(), allowed);
    }
    Ok(())
}

/// Claude Desktop shows the bundle's own list; it had fallen 33 tools behind.
#[test]
fn the_bundle_lists_every_tool_and_asks_for_the_folders() -> Done {
    let manifest: Value = serde_json::from_str(include_str!("../../../../mcpb/manifest.json"))?;
    let p = Place::new("bundle")?;
    let ask = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"});
    let (_, said) = p.run(&[READ, &p.at("read"), WRITE, &p.at("write")], &[ask])?;
    let names = |v: &Value| -> Vec<String> {
        let tools = v.as_array().into_iter().flatten();
        tools
            .filter_map(|t| t["name"].as_str().map(str::to_owned))
            .collect()
    };
    let mut real = names(&first(&said)["result"]["tools"]);
    let mut listed = names(&manifest["tools"]);
    real.sort();
    listed.sort();
    assert!(!real.is_empty());
    assert_eq!(real, listed);
    let args = manifest["server"]["mcp_config"]["args"].to_string();
    assert!(args.contains(READ) && args.contains(WRITE), "{args}");
    Ok(())
}
