//! The engine as a Model Context Protocol server: the tools of [`crate::api`] as its tools.
//!
//! An agent that connects is shown thirteen tools, and little about each. The world is
//! asked about with one of them, `query`, and acted on with one, `act`; the kinds of query
//! and the actions are listed in their descriptions, a line each. What a kind takes and
//! answers the agent loads with `describe`, for the kinds it names, when it needs them.
//!
//! Nothing is described here: the tools are [`api::methods`].
//!
//! This module is the protocol without the pipe. [`Server::handle_line`] takes one message
//! and gives the reply, so it is tested without a process; the command reads lines from its
//! input and writes the replies to its output.
//!
//! Both eras of the protocol are served, told apart by how a request is written:
//!
//! - a request that carries its protocol version in `_meta` (revision 2026-07-28) is
//!   answered on its own, with `resultType` in the result;
//! - a client that opens with `initialize` (2025-11-25 and earlier) is answered as those
//!   revisions say.

use serde_json::{json, Map, Value};

use crate::api::{self, Group, Host, Method};
use crate::scenario::Scenario;
use crate::session::Engine;

/// The revision that has no handshake: each request says its version.
const MODERN_VERSION: &str = "2026-07-28";
/// The revisions that begin with `initialize`, the newest first.
const LEGACY_VERSIONS: [&str; 4] = ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];

const VERSION_KEY: &str = "io.modelcontextprotocol/protocolVersion";
const CLIENT_CAPABILITIES_KEY: &str = "io.modelcontextprotocol/clientCapabilities";
const SERVER_INFO_KEY: &str = "io.modelcontextprotocol/serverInfo";

const PARSE_ERROR: i64 = -32700;
const INVALID_REQUEST: i64 = -32600;
const METHOD_NOT_FOUND: i64 = -32601;
const INVALID_PARAMS: i64 = -32602;
const UNSUPPORTED_VERSION: i64 = -32022;

/// How long a client may keep the list of tools or a guide: they do not change while the
/// server runs.
const LISTS_KEEP_FOR_MS: u64 = 3_600_000;

const INSTRUCTIONS: &str = "\
chemsim runs quantum molecular dynamics of one small world of atoms. You ask about the \
world, act on it, and let time pass, each with a tool.

Begin with `start`, which loads a scenario: no world is loaded until then. Its answer says \
what the world has and which parameters the scenario has.

Ask about the world with `query` and act on it with `act`. Each has several kinds, which \
its description lists, and takes one of them written whole: { \"ask\": { \"query\": \
\"distance\", ... } }, { \"do\": { \"action\": \"push\", ... } }. Before you use a kind for \
the first time, `describe` it: that gives its arguments, an example to send as it is, and \
what it answers.

Time passes only when you call `run`, which says for how long. To be told when something \
happens, `watch` for it with \"pause\": true and `run`: the run comes back where it happened.

Every amount is written with its unit: { \"unit\": \"A\", \"amount\": 3.2 }. A refusal says \
what is wrong and has `consequence`: `mistake` (change the request), `not_now` (the world \
is not in a state for it) or `engine_failed` (the calculator failed).

`guide` gives a short text on how a run goes, how atoms are named, how amounts are written. \
To write a scenario yourself, `describe` \"scenario\" first.";

/// A JSON-RPC error: the code and what to say.
struct ProtocolError {
    code: i64,
    message: String,
    data: Option<Value>,
}

impl ProtocolError {
    fn new(code: i64, message: impl Into<String>) -> ProtocolError {
        ProtocolError {
            code,
            message: message.into(),
            data: None,
        }
    }
}

/// One server: an engine with the world it holds, if one is loaded, and who its client is in
/// the journal.
pub struct Server {
    host: Host,
    /// The name the client's actions go into the journal under.
    caller: String,
}

impl Server {
    pub fn new(engine: Engine, caller: impl Into<String>) -> Server {
        Server {
            host: Host::new(engine),
            caller: caller.into(),
        }
    }

    /// Takes one message as a line of text and gives the line to answer with, if the
    /// message wants an answer.
    pub fn handle_line(&mut self, line: &str) -> Option<String> {
        let reply = match serde_json::from_str::<Value>(line) {
            Ok(message) => self.handle(&message),
            Err(error) => Some(error_reply(
                &Value::Null,
                &ProtocolError::new(PARSE_ERROR, format!("not JSON: {error}")),
            )),
        };
        // One message is one line: the text of JSON written this way has no line breaks.
        reply.map(|reply| reply.to_string())
    }

    /// Takes one message and gives the reply. `None`: it was a notification, which is not
    /// answered.
    pub fn handle(&mut self, message: &Value) -> Option<Value> {
        let method = message.get("method").and_then(Value::as_str);
        let id = message.get("id");
        let (Some(method), Some(id)) = (method, id) else {
            // A notification (a method and no id) is taken note of and not answered. What
            // is neither a request nor a notification, and has an id, is told so.
            let is_a_notification = method.is_some();
            let has_an_id = id.is_some_and(|id| !id.is_null());
            if is_a_notification || !has_an_id {
                return None;
            }
            let not_a_request = ProtocolError::new(INVALID_REQUEST, "a request has a method");
            return Some(error_reply(id.unwrap_or(&Value::Null), &not_a_request));
        };

        let no_params = json!({});
        let params = message.get("params").unwrap_or(&no_params);
        let is_modern = params
            .get("_meta")
            .is_some_and(|meta| meta.get(VERSION_KEY).is_some());
        let answered = match self.check_version(params, is_modern) {
            Ok(()) => self.answer(method, params),
            Err(error) => Err(error),
        };
        Some(match answered {
            Ok(mut result) => {
                if is_modern {
                    result["resultType"] = json!("complete");
                    result["_meta"] = json!({ SERVER_INFO_KEY: server_info() });
                }
                json!({ "jsonrpc": "2.0", "id": id, "result": result })
            }
            Err(error) => error_reply(id, &error),
        })
    }

    /// A request that says its version must say one this server speaks, and what its
    /// client can do.
    fn check_version(
        &self,
        params: &Value,
        is_modern: bool,
    ) -> std::result::Result<(), ProtocolError> {
        if !is_modern {
            return Ok(());
        }
        let meta = &params["_meta"];
        let requested = meta[VERSION_KEY].as_str().unwrap_or_default();
        if requested != MODERN_VERSION {
            return Err(ProtocolError {
                code: UNSUPPORTED_VERSION,
                message: "Unsupported protocol version".into(),
                data: Some(json!({ "supported": [MODERN_VERSION], "requested": requested })),
            });
        }
        if !meta[CLIENT_CAPABILITIES_KEY].is_object() {
            return Err(ProtocolError::new(
                INVALID_PARAMS,
                format!("_meta has no \"{CLIENT_CAPABILITIES_KEY}\""),
            ));
        }
        Ok(())
    }

    fn answer(
        &mut self,
        method: &str,
        params: &Value,
    ) -> std::result::Result<Value, ProtocolError> {
        match method {
            "initialize" => Ok(self.initialize(params)),
            "server/discover" => Ok(json!({
                "supportedVersions": [MODERN_VERSION],
                "capabilities": capabilities(),
                "instructions": INSTRUCTIONS,
                "ttlMs": LISTS_KEEP_FOR_MS,
                "cacheScope": "public"
            })),
            "ping" => Ok(json!({})),
            "tools/list" => Ok(json!({
                "tools": tools(),
                "ttlMs": LISTS_KEEP_FOR_MS,
                "cacheScope": "public"
            })),
            "tools/call" => self.call_tool(params),
            "resources/list" => Ok(json!({
                "resources": resources(),
                "ttlMs": LISTS_KEEP_FOR_MS,
                "cacheScope": "public"
            })),
            "resources/read" => read_resource(params),
            other => Err(ProtocolError::new(
                METHOD_NOT_FOUND,
                format!("Method not found: {other}"),
            )),
        }
    }

    /// The handshake of the revisions that have one. The client says the version it speaks;
    /// the server answers with that version if it speaks it, otherwise with its newest.
    fn initialize(&self, params: &Value) -> Value {
        let requested = params["protocolVersion"].as_str().unwrap_or_default();
        let version = if LEGACY_VERSIONS.contains(&requested) {
            requested
        } else {
            LEGACY_VERSIONS[0]
        };
        json!({
            "protocolVersion": version,
            "capabilities": capabilities(),
            "serverInfo": server_info(),
            "instructions": INSTRUCTIONS
        })
    }

    /// Calls a tool. A tool that is not there is an error of the protocol; whatever the
    /// engine refuses is a result with `isError`, which the agent reads and acts on.
    fn call_tool(&mut self, params: &Value) -> std::result::Result<Value, ProtocolError> {
        let name = params["name"].as_str().ok_or_else(|| {
            ProtocolError::new(
                INVALID_PARAMS,
                "tools/call names a tool: { name, arguments }",
            )
        })?;
        let no_arguments = json!({});
        let arguments = params.get("arguments").unwrap_or(&no_arguments);

        let is_a_tool = api::methods().iter().any(|method| method.name == name);
        if !is_a_tool {
            return Err(ProtocolError::new(
                INVALID_PARAMS,
                format!("Unknown tool: {name}"),
            ));
        }
        let answer = self.host.call(&self.caller, name, arguments);
        // A reply is given twice: as it is, for a client that reads its schema, and as
        // text. A refusal is given as text: it is not what the schema of a reply describes.
        let mut result = json!({
            "content": [{ "type": "text", "text": answer.to_string() }],
            "isError": api::is_refusal(&answer)
        });
        if !api::is_refusal(&answer) {
            result["structuredContent"] = answer;
        }
        Ok(result)
    }
}

fn server_info() -> Value {
    json!({ "name": "chemsim", "title": "chemsim", "version": env!("CARGO_PKG_VERSION") })
}

fn capabilities() -> Value {
    json!({ "tools": {}, "resources": {} })
}

fn error_reply(id: &Value, error: &ProtocolError) -> Value {
    let mut written = json!({ "code": error.code, "message": error.message });
    if let Some(data) = &error.data {
        written["data"] = data.clone();
    }
    json!({ "jsonrpc": "2.0", "id": id, "error": written })
}

/// The tools: those of the engine.
fn tools() -> Vec<Value> {
    api::methods().iter().map(tool_of).collect()
}

/// A tool of the engine as a tool of the protocol. For one that is written in many kinds,
/// the kinds are listed in its description, a line each; what each takes is for `describe`.
fn tool_of(method: &Method) -> Value {
    let mut description = method.about.to_string();
    if !method.kinds.is_empty() {
        description.push_str("\n\nThe kinds:");
        for (name, about) in &method.kinds {
            description.push_str(&format!("\n- {name}: {about}"));
        }
    }
    description.push_str(&format!("\n\nExample arguments: {}", method.example));
    json!({
        "name": method.name,
        "description": description,
        "inputSchema": method.schema(),
        "annotations": {
            "readOnlyHint": method.only_reads(),
            // Loading a world lets go of the one that was loaded.
            "destructiveHint": method.group == Group::Begin,
            "openWorldHint": false
        }
    })
}

fn guide_uri(name: &str) -> String {
    format!("chemsim://guide/{name}")
}

const SCENARIO_SCHEMA_URI: &str = "chemsim://schema/scenario";

fn resources() -> Vec<Value> {
    let mut resources = vec![json!({
        "uri": SCENARIO_SCHEMA_URI,
        "name": "scenario schema",
        "title": "The JSON Schema of a scenario",
        "description": "How a scenario is written, down to its actions and events: read it \
                        before writing one for `start`, or to read a journal or a saved world",
        "mimeType": "application/schema+json"
    })];
    for guide in api::GUIDES {
        resources.push(json!({
            "uri": guide_uri(guide.name),
            "name": guide.name,
            "title": guide.title,
            "description": guide.title,
            "mimeType": "text/plain"
        }));
    }
    resources
}

fn read_resource(params: &Value) -> std::result::Result<Value, ProtocolError> {
    let uri = params["uri"].as_str().unwrap_or_default();
    if uri == SCENARIO_SCHEMA_URI {
        return Ok(json!({
            "contents": [{
                "uri": uri,
                "mimeType": "application/schema+json",
                "text": Scenario::schema().to_string()
            }],
            "ttlMs": LISTS_KEEP_FOR_MS,
            "cacheScope": "public"
        }));
    }
    let guide = api::GUIDES
        .iter()
        .find(|guide| guide_uri(guide.name) == uri)
        .ok_or_else(|| ProtocolError::new(INVALID_PARAMS, format!("Unknown resource: {uri}")))?;
    let mut contents = Map::new();
    contents.insert("uri".into(), json!(uri));
    contents.insert("mimeType".into(), json!("text/plain"));
    contents.insert("text".into(), json!(guide.text));
    Ok(json!({
        "contents": [contents],
        "ttlMs": LISTS_KEEP_FOR_MS,
        "cacheScope": "public"
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::integrate::tests::Springs;
    use crate::scenario::tests::two_hydrogens;

    fn server() -> Server {
        let engine = crate::session::tests::engine_on(|| Box::new(Springs::new()));
        Server::new(engine, "ai")
    }

    /// A request as a client of the revisions with a handshake writes it.
    fn ask(server: &mut Server, method: &str, params: Value) -> Value {
        let request = json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params });
        let reply = server.handle_line(&request.to_string()).unwrap();
        assert!(!reply.contains('\n'), "one message is one line");
        serde_json::from_str(&reply).unwrap()
    }

    /// The result of a tool.
    fn call(server: &mut Server, name: &str, arguments: Value) -> Value {
        let params = json!({ "name": name, "arguments": arguments });
        ask(server, "tools/call", params)["result"].clone()
    }

    /// What a refusal says: it is given as text.
    fn refusal_in(result: &Value) -> Value {
        assert_eq!(result["isError"], json!(true), "{result}");
        assert!(result.get("structuredContent").is_none(), "{result}");
        serde_json::from_str(result["content"][0]["text"].as_str().unwrap()).unwrap()
    }

    #[test]
    fn a_client_that_opens_with_initialize_is_answered_in_its_version() {
        let mut server = server();
        let hello = json!({
            "protocolVersion": "2025-06-18", "capabilities": {},
            "clientInfo": { "name": "test", "version": "1" }
        });
        let reply = ask(&mut server, "initialize", hello);
        let result = &reply["result"];
        assert_eq!(result["protocolVersion"], json!("2025-06-18"));
        assert_eq!(
            result["capabilities"],
            json!({ "tools": {}, "resources": {} })
        );
        assert_eq!(result["serverInfo"]["name"], json!("chemsim"));
        assert!(result["instructions"]
            .as_str()
            .unwrap()
            .contains("`describe`"));
        assert!(
            result.get("resultType").is_none(),
            "that is of the later revision"
        );

        // A version it does not speak is answered with the newest it does.
        let from_the_future = json!({ "protocolVersion": "2099-01-01" });
        let reply = ask(&mut server, "initialize", from_the_future);
        assert_eq!(reply["result"]["protocolVersion"], json!("2025-11-25"));

        // A notification is not answered; a ping is.
        let initialized = json!({ "jsonrpc": "2.0", "method": "notifications/initialized" });
        assert_eq!(server.handle_line(&initialized.to_string()), None);
        assert_eq!(ask(&mut server, "ping", json!({}))["result"], json!({}));
    }

    #[test]
    fn a_request_that_says_its_version_is_answered_on_its_own() {
        let mut server = server();
        let meta = |version: &str| {
            json!({ "_meta": {
                VERSION_KEY: version,
                CLIENT_CAPABILITIES_KEY: {},
                "io.modelcontextprotocol/clientInfo": { "name": "test", "version": "1" }
            } })
        };
        let discovered = ask(&mut server, "server/discover", meta(MODERN_VERSION));
        let result = &discovered["result"];
        assert_eq!(result["resultType"], json!("complete"));
        assert_eq!(result["supportedVersions"], json!([MODERN_VERSION]));
        assert_eq!(
            result["capabilities"],
            json!({ "tools": {}, "resources": {} })
        );
        assert_eq!(result["_meta"][SERVER_INFO_KEY]["name"], json!("chemsim"));

        let listed = ask(&mut server, "tools/list", meta(MODERN_VERSION));
        assert_eq!(listed["result"]["resultType"], json!("complete"));
        assert_eq!(listed["result"]["cacheScope"], json!("public"));

        let other = ask(&mut server, "tools/list", meta("2027-01-01"));
        assert_eq!(other["error"]["code"], json!(UNSUPPORTED_VERSION));
        assert_eq!(other["error"]["data"]["supported"], json!([MODERN_VERSION]));
        assert_eq!(other["error"]["data"]["requested"], json!("2027-01-01"));

        let without_capabilities = json!({ "_meta": { VERSION_KEY: MODERN_VERSION } });
        let silent = ask(&mut server, "tools/list", without_capabilities);
        assert_eq!(silent["error"]["code"], json!(INVALID_PARAMS));
    }

    #[test]
    fn an_agent_is_shown_thirteen_tools_and_little_about_each() {
        let mut server = server();
        let listed = ask(&mut server, "tools/list", json!({}));
        let tools = listed["result"]["tools"].as_array().unwrap();
        let names: Vec<&str> = tools
            .iter()
            .map(|tool| tool["name"].as_str().unwrap())
            .collect();
        let of_the_engine: Vec<&str> = api::methods().iter().map(|method| method.name).collect();
        assert_eq!(names, of_the_engine);
        assert_eq!(names.len(), 13);

        // The whole list is what an agent reads before it has asked for anything.
        let size = listed["result"]["tools"].to_string().len();
        assert!(size < 16_000, "the list of tools is {size} bytes");
        for tool in tools {
            let name = &tool["name"];
            assert_eq!(tool["inputSchema"]["type"], json!("object"), "{name}");
            assert_eq!(
                tool["inputSchema"]["additionalProperties"],
                json!(false),
                "{name}"
            );
            let missing = crate::shape::references_to_nowhere(&tool["inputSchema"]);
            assert!(missing.is_empty(), "{name} refers to {missing:?}");
            // Every argument that is an object or a list is said to be one, in the schema
            // of the tool itself: a client that is not told hands it over as a text.
            let properties = tool["inputSchema"]["properties"].as_object().unwrap();
            for (argument, schema) in properties {
                assert!(
                    schema["type"].is_string(),
                    "{name}.{argument} has no type: {schema}"
                );
            }
        }
        let named = |name: &str| tools.iter().find(|tool| tool["name"] == name).unwrap();
        let type_of = |tool: &str, argument: &str| {
            named(tool)["inputSchema"]["properties"][argument]["type"].clone()
        };
        assert_eq!(type_of("query", "ask"), json!("object"));
        assert_eq!(type_of("act", "do"), json!("object"));
        assert_eq!(type_of("run", "for"), json!("object"));
        assert_eq!(type_of("watch", "when"), json!("object"));
        assert_eq!(type_of("start", "scenario"), json!("object"));
        assert_eq!(type_of("describe", "names"), json!("array"));

        // The client sees which tool only reads and which changes the world.
        assert_eq!(named("query")["annotations"]["readOnlyHint"], json!(true));
        assert_eq!(named("act")["annotations"]["readOnlyHint"], json!(false));
        assert_eq!(
            named("start")["annotations"]["destructiveHint"],
            json!(true)
        );

        // `query` lists its kinds, a line each, and takes what is asked as one object.
        let query = named("query");
        let description = query["description"].as_str().unwrap();
        assert!(description.contains("\n- distance: The distance between two points."));
        assert!(description.contains("\n- energy: The energy of the world."));
        assert_eq!(query["inputSchema"]["required"], json!(["ask"]));
        let act = named("act");
        assert!(act["description"].as_str().unwrap().contains("\n- push: "));
        assert_eq!(act["inputSchema"]["required"], json!(["do"]));

        // What is large is named in a schema and not written out.
        let scenario = &named("start")["inputSchema"]["$defs"]["scenario"];
        assert!(scenario["description"]
            .as_str()
            .unwrap()
            .contains("`describe`"));
        assert!(scenario.get("properties").is_none());
        let asked = &query["inputSchema"]["$defs"]["query"];
        assert!(asked["description"]
            .as_str()
            .unwrap()
            .contains("`describe`"));
        assert_eq!(asked["type"], json!("object"));
    }

    #[test]
    fn an_agent_goes_from_a_kind_in_the_list_to_a_call() {
        let mut server = server();
        // 1. How is the kind I chose written? Its schema, an example, what it answers.
        let described = call(&mut server, "describe", json!({ "names": ["distance"] }));
        assert_eq!(described["isError"], json!(false), "{described}");
        let distance = &described["structuredContent"]["described"][0];
        assert_eq!(
            distance["written"]["required"],
            json!(["query", "from", "to"])
        );
        // The example is the arguments of the tool, to be sent as they are.
        let whole = json!({ "ask": { "query": "distance", "from": "N1", "to": "B1" } });
        assert_eq!(distance["example"], whole);

        // 2. Load a world, and ask as the example is written.
        let started = call(&mut server, "start", json!({ "scenario": two_hydrogens() }));
        assert_eq!(started["isError"], json!(false), "{started}");
        let world = &started["structuredContent"]["world"];
        assert_eq!(world["fragments"][0]["name"], json!("left"));

        let between = json!({ "ask": { "query": "distance", "from": "left", "to": "right" } });
        let asked = call(&mut server, "query", between);
        let answer = &asked["structuredContent"]["answer"];
        assert!(
            (answer["amount"].as_f64().unwrap() - 3.0).abs() < 1e-9,
            "{asked}"
        );
        // The text is the same answer, for a client that reads only text.
        let text = asked["content"][0]["text"].as_str().unwrap();
        let text: Value = serde_json::from_str(text).unwrap();
        assert_eq!(text, asked["structuredContent"]);

        // A list inside what is asked arrives as a list.
        let four = json!({ "ask": { "query": "dihedral", "points": ["H1", "H2", "H3", "H4"] } });
        let turned = call(&mut server, "query", four);
        assert_eq!(turned["isError"], json!(false), "{turned}");
        assert_eq!(turned["structuredContent"]["answer"]["unit"], json!("deg"));

        // 3. Act, and let time pass.
        let push = json!({ "do": {
            "action": "push", "what": "left", "toward": "right",
            "energy": { "unit": "kcal_mol", "amount": 3 }
        } });
        let done = call(&mut server, "act", push);
        let resolved = &done["structuredContent"]["resolved"];
        assert_eq!(resolved[0]["action"], json!("set_state"), "{done}");
        let for_a_while = json!({ "for": { "unit": "fs", "amount": 100 } });
        let ran = call(&mut server, "run", for_a_while);
        assert_eq!(ran["structuredContent"]["state"], json!("paused"));
        assert_eq!(ran["structuredContent"]["on"], json!(["time is up"]));
    }

    #[test]
    fn what_the_engine_refuses_is_an_answer_to_read_and_not_an_error_of_the_protocol() {
        let mut server = server();
        // Before a world is loaded a tool says what to do, and nothing was written wrong.
        let early = call(&mut server, "query", json!({ "ask": { "query": "world" } }));
        let refusal = refusal_in(&early);
        assert_eq!(refusal["consequence"], json!("not_now"));
        assert!(refusal["error"].as_str().unwrap().contains("`start`"));

        call(&mut server, "start", json!({ "scenario": two_hydrogens() }));
        let half = json!({ "ask": { "query": "distance", "from": "left" } });
        let refused = call(&mut server, "query", half);
        let refusal = refusal_in(&refused);
        assert_eq!(refusal["error"], json!("distance: missing field `to`"));

        // A query that is not handed over as `ask` is told how it is.
        let bare = json!({ "query": "distance", "from": "left", "to": "right" });
        let refused = call(&mut server, "query", bare);
        let refusal = refusal_in(&refused);
        assert_eq!(
            refusal["error"],
            json!("query: unknown field `query`; it may have: ask")
        );

        let mut wrong = two_hydrogens();
        wrong["model"]["calculator"]["name"] = json!("GFN9");
        let refused = call(&mut server, "start", json!({ "scenario": wrong }));
        let refusal = refusal_in(&refused);
        let message = refusal["error"].as_str().unwrap();
        assert!(
            message.starts_with("model: calculator.name: no calculator \"GFN9\""),
            "{message}"
        );

        let unknown = call(&mut server, "describe", json!({ "names": ["weigh"] }));
        let refusal = refusal_in(&unknown);
        let message = refusal["error"].as_str().unwrap();
        assert!(
            message.starts_with("describe: nothing is called \"weigh\""),
            "{message}"
        );
    }

    #[test]
    fn the_guides_and_the_schema_of_a_scenario_are_resources_too() {
        let mut server = server();
        let listed = ask(&mut server, "resources/list", json!({}));
        let resources = listed["result"]["resources"].as_array().unwrap();
        assert_eq!(resources.len(), api::GUIDES.len() + 1);
        assert_eq!(resources[0]["uri"], json!("chemsim://schema/scenario"));
        assert_eq!(resources[1]["uri"], json!("chemsim://guide/run"));

        let guide = json!({ "uri": "chemsim://guide/run" });
        let read = ask(&mut server, "resources/read", guide);
        let text = read["result"]["contents"][0]["text"].as_str().unwrap();
        assert!(text.contains("A run is in one of four states"));
        let schema = json!({ "uri": "chemsim://schema/scenario" });
        let read = ask(&mut server, "resources/read", schema);
        let text = read["result"]["contents"][0]["text"].as_str().unwrap();
        let schema: Value = serde_json::from_str(text).unwrap();
        assert_eq!(schema["required"], json!(["format", "model"]));

        let unknown = json!({ "uri": "chemsim://guide/x" });
        let refused = ask(&mut server, "resources/read", unknown);
        assert_eq!(refused["error"]["code"], json!(INVALID_PARAMS));
    }

    #[test]
    fn what_is_not_a_request_of_the_protocol_is_told_so() {
        let mut server = server();
        let unknown = ask(&mut server, "prompts/list", json!({}));
        assert_eq!(unknown["error"]["code"], json!(METHOD_NOT_FOUND));
        // A kind of query is not a tool: it is asked with the tool `query`.
        let no_tool = json!({ "name": "distance", "arguments": {} });
        let refused = ask(&mut server, "tools/call", no_tool);
        assert_eq!(refused["error"]["code"], json!(INVALID_PARAMS));
        assert_eq!(refused["error"]["message"], json!("Unknown tool: distance"));

        let reply = server.handle_line("{ not json").unwrap();
        let not_json: Value = serde_json::from_str(&reply).unwrap();
        assert_eq!(not_json["error"]["code"], json!(PARSE_ERROR));
        assert_eq!(not_json["id"], Value::Null);
    }
}
