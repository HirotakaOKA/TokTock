//! Private, offline App Server double for scripts/quota_check.py. Never packaged.
use serde_json::{Value, json};
use std::{
    env, fs,
    io::{self, BufRead, Write},
    path::Path,
    process, thread,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

fn record(root: &Path, name: &str) {
    let mut file = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(root.join("calls"))
        .unwrap();
    writeln!(file, "{} {name}", process::id()).unwrap();
}

fn reply(id: &Value, result: Value) {
    println!("{}", json!({"id":id,"result":result}));
}

fn rpc_error(id: &Value, code: i32) {
    println!(
        "{}",
        json!({"id":id,"error":{"code":code,"message":"synthetic-private-secret"}})
    );
}

fn routing_ready() {
    println!(
        "{}",
        json!({"method":"account/updated","params":{"reason":"workspaceRoutingReady"}})
    );
}

fn run(root: &Path) {
    let mut initialized = false;
    let mut n = 0;
    let mut reads = 0;
    let mut account_reads = 0;
    let mut identity_reads = 0;
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs();
    record(root, "start");
    for line in io::stdin().lock().lines().map_while(Result::ok) {
        let msg: Value = serde_json::from_str(&line).unwrap();
        let id = &msg["id"];
        let method = msg["method"].as_str().unwrap();
        let params = &msg["params"];
        let mode = fs::read_to_string(root.join("mode")).unwrap();
        let mode = mode.trim();
        let workspace = if mode == "south" || mode == "workspace-race" && reads > 0 {
            "workspace-south"
        } else {
            "workspace-north"
        };
        let user = if mode == "other"
            || mode == "race" && reads > 0
            || mode == "account-race" && account_reads > 0
        {
            "private-other"
        } else {
            "private-user"
        };
        assert!(initialized || matches!(method, "initialize" | "initialized"));
        if method != "initialized" {
            n += 1;
            assert_eq!(id, n);
        }
        record(root, method);
        match method {
            "initialize" => {
                assert_eq!(params["capabilities"]["experimentalApi"], true);
                assert_eq!(params["capabilities"]["explicitGatewayOauth"], true);
                if mode == "init-failure" {
                    eprintln!("synthetic-private-secret");
                    rpc_error(id, -32603);
                } else {
                    reply(id, json!({"codexHome":root, "userAgent":"synthetic"}));
                }
            }
            "initialized" => {
                assert_eq!(n, 1);
                initialized = true;
                if mode == "routing-early" {
                    routing_ready();
                }
            }
            "config/read" => {
                assert_eq!(params["includeLayers"], false);
                let provider = if mode == "custom" {
                    json!("third_party")
                } else {
                    Value::Null
                };
                reply(
                    id,
                    json!({"config":{"model_provider":provider,"chatgpt_base_url":"https://chatgpt.com/backend-api/","irrelevant":"synthetic-private-secret"}}),
                );
            }
            "accountSession/list" => {
                assert_eq!(params["refreshWorkspaceMetadata"], false);
                if matches!(mode, "no-list" | "no-list-no-user") {
                    rpc_error(id, -32601);
                } else if mode == "legacy" {
                    rpc_error(id, -32600);
                } else if mode == "list-invalid-params" {
                    rpc_error(id, -32602);
                } else if mode == "logout" {
                    reply(id, json!({"activeSessionId":null,"sessions":[]}));
                } else {
                    let user = if mode == "unverified" {
                        Value::Null
                    } else {
                        json!(user)
                    };
                    reply(
                        id,
                        json!({"activeSessionId":"login","sessions":[{
                            "sessionId":"login","isActive":true,"userId":user,"selectedWorkspaceAccountId":workspace,
                            "email":"private@example.invalid"
                        }]}),
                    );
                }
            }
            "account/read" => {
                assert_eq!(params["refreshToken"], false);
                identity_reads += 1;
                let kind = if mode == "key" { "apiKey" } else { "chatgpt" };
                let pending = mode == "routing-never"
                    || matches!(mode, "routing-early" | "routing-late") && identity_reads == 1;
                let routing = if pending {
                    Value::Null
                } else {
                    json!({"chatgptAccountId":workspace,"backendOrigin":"https://chatgpt.com",
                        "accountRoutingOverride":"NO_CONSTRAINT"})
                };
                reply(
                    id,
                    if mode == "logout" {
                        json!({"account":null,"userId":null,"requiresOpenaiAuth":true,"workspaceRouting":null})
                    } else if mode == "legacy" {
                        json!({"account":{"type":"chatgpt"},"requiresOpenaiAuth":true})
                    } else if mode == "owner-without-user" {
                        json!({"account":{"type":"chatgpt"},"requiresOpenaiAuth":true,"workspaceRouting":routing})
                    } else {
                        json!({"account":{"type":kind,"email":"private@example.invalid","planType":"plus"},
                            "userId":if mode == "no-list-no-user" { Value::Null } else { json!(user) },
                            "requiresOpenaiAuth":true,"workspaceRouting":routing})
                    },
                );
                if mode == "routing-late" && identity_reads == 1 {
                    io::stdout().flush().unwrap();
                    thread::sleep(Duration::from_millis(150));
                    routing_ready();
                    routing_ready();
                }
            }
            "account/rateLimits/read" => {
                assert_eq!(params, &json!({"excludeResetCreditDetails":true}));
                reads += 1;
                if mode == "hang" {
                    thread::sleep(Duration::from_secs(90));
                    return;
                }
                if mode == "crash" {
                    process::exit(3)
                }
                if mode == "malformed" {
                    println!("malformed");
                    continue;
                }
                if mode == "oversize" {
                    println!("{}", "x".repeat(1_100_000));
                    continue;
                }
                if let Some(code) = match mode {
                    "network" => Some(-32603),
                    "denied" => Some(-32600),
                    "method-removed" => Some(-32601),
                    _ => None,
                } {
                    println!(
                        "{}",
                        json!({"id":id,"error":{"code":code,"message":"synthetic-private-secret"}})
                    );
                    continue;
                }
                if mode == "slow" {
                    thread::sleep(Duration::from_millis(700));
                }
                let used = match mode {
                    "zero" => 0,
                    "full" => 100,
                    "other" => 32,
                    "south" => 83,
                    "notify" if reads > 1 => 74,
                    "slow" => 71,
                    "nullable-aba" | "workspace-race" => 97,
                    _ => 68,
                };
                let reset = match mode {
                    "expired" => now - 10,
                    "imminent" => now + 4,
                    _ => now + 2 * 86400 + 5 * 3600 + 1350,
                };
                let mut weekly =
                    json!({"usedPercent":used,"windowDurationMins":10080,"resetsAt":reset});
                let mut short =
                    json!({"usedPercent":23,"windowDurationMins":300,"resetsAt":now+9045});
                if matches!(mode, "nullable" | "no-limit-owner") {
                    short["usedPercent"] = json!(42);
                }
                if mode == "forecast" {
                    let fixed: Value =
                        serde_json::from_slice(&fs::read(root.join("forecast.json")).unwrap())
                            .unwrap();
                    weekly = fixed["weekly"].clone();
                    short = fixed["short"].clone();
                }
                if matches!(mode, "weekly" | "weekly-secondary") {
                    short = Value::Null;
                }
                if mode == "partial" {
                    weekly = Value::Null;
                }
                if mode == "unknown" {
                    weekly["windowDurationMins"] = json!(500);
                    short = Value::Null;
                }
                if matches!(mode, "swap" | "weekly-secondary") {
                    std::mem::swap(&mut short, &mut weekly);
                }
                let response_owner = if mode == "mismatch" {
                    "workspace-wrong"
                } else {
                    workspace
                };
                let extra = json!({"limitId":"codex_extra","primary":{"usedPercent":95,"windowDurationMins":10080}});
                let data = json!({"limitId":"codex","limitName":"private@example.invalid","primary":weekly,"secondary":short,
                    "rateLimitReachedType": if mode=="blocked" {json!("rate_limit_reached")} else {Value::Null}});
                if matches!(mode, "changed" | "nullable-aba") {
                    for _ in 0..if mode == "nullable-aba" { 2 } else { 1 } {
                        println!(
                            "{}",
                            json!({"method":"account/updated","params":{"reason":null}})
                        );
                    }
                }
                let mut result = json!({"accountId":response_owner,"ordinaryUsageAllowed":mode!="blocked",
                    "rateLimits":extra,"rateLimitsByLimitId":{"codex":data,"codex_extra":extra}});
                if matches!(
                    mode,
                    "nullable" | "nullable-aba" | "workspace-race" | "no-list"
                ) {
                    result["accountId"] = Value::Null;
                    result["ordinaryUsageAllowed"] = Value::Null;
                } else if mode == "no-limit-owner" {
                    let fields = result.as_object_mut().unwrap();
                    fields.remove("accountId");
                    fields.remove("ordinaryUsageAllowed");
                }
                reply(id, result);
                if mode == "notify" && reads == 1 {
                    for _ in 0..64 {
                        println!(
                            "{}",
                            json!({"method":"account/rateLimits/updated","params":{
                            "rateLimits":{"primary":{"usedPercent":99,"windowDurationMins":300},"secondary":null}}})
                        );
                    }
                }
            }
            "account/usage/read" => {
                assert!(params.is_null());
                account_reads += 1;
                if mode == "account-unsupported" {
                    println!(
                        "{}",
                        json!({"id":id,"error":{"code":-32601,"message":"synthetic-private-secret"}})
                    );
                } else {
                    reply(
                        id,
                        json!({
                            "summary": {
                                "lifetimeTokens": if mode == "account-empty" { None } else { Some(5_607_640_207_u64) },
                                "peakDailyTokens":null, "currentStreakDays":0,
                            },
                            "dailyUsageBuckets": if mode == "account-empty" { Value::Null } else {
                                json!([
                                    {"startDate":"2026-07-03","tokens":null},
                                    {"startDate":"2026-07-01","tokens":300},
                                    {"startDate":"2026-07-02","tokens":0}
                                ])
                            },
                            "threadUsage":{"ignored":"synthetic-private-secret"},
                        }),
                    );
                }
            }
            _ => panic!("unexpected RPC"),
        }
        io::stdout().flush().unwrap();
    }
    record(root, "exit");
}

fn main() {
    let prefix: Vec<_> = env::args().skip(1).take(2).collect();
    if prefix != ["app-server", "--stdio"] {
        process::exit(2);
    }
    let Some(home) = env::var_os("CODEX_HOME") else {
        process::exit(2)
    };
    let root = Path::new(&home);
    if !root.join("toktock-fixture").is_file() {
        process::exit(2)
    }
    run(root);
}
