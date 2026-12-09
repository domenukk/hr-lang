//! 🔗 HR-Lang interpreter integration for the chat platform.
//!
//! Bridges the Rust chat application with the HR-lang scripting engine,
//! allowing business logic (moderation, formatting, roles) to be written
//! in HR-lang and executed from Rust without source-string interpolation
//! or per-message re-parsing.

use std::{
    path::{Path, PathBuf},
    sync::OnceLock,
};

use hr_lang::{
    ast::Program,
    interpreter::{
        call_function_in_env, env::Env, interpret_with_env, load_module_into_env, value::Value,
    },
    lexer::tokenize,
    parser::parse,
    stdlib::rust_bridge,
};

use crate::models::ChatState;

static COMMANDS_MODULE_CACHE: OnceLock<Result<Program, String>> = OnceLock::new();
static MODERATION_MODULE_CACHE: OnceLock<Result<Program, String>> = OnceLock::new();
static ROOMS_COMMAND_PROGRAM_CACHE: OnceLock<Result<Program, String>> = OnceLock::new();
static USERS_COMMAND_PROGRAM_CACHE: OnceLock<Result<Program, String>> = OnceLock::new();

const ROOMS_COMMAND_SNIPPET: &str = "\
jk rooms ~> chat_list_rooms // >_<
jk count ~> #rooms >_<
jk i ~> 0 >_<
jk res ~> {{Rooms:}} >_<
doomscroll i <3 count {uwu}
    res ~> res o_o {{\n - }} o_o rooms@i >_<
    i ~> i +_+ 1 >_<
{owo}
jk cmd_output ~> format_command_response res // >_<
";

const USERS_COMMAND_SNIPPET: &str = "\
jk users ~> chat_list_users // >_<
jk count ~> #users >_<
jk i ~> 0 >_<
jk res ~> {{Online Users:}} >_<
doomscroll i <3 count {uwu}
    jk u ~> users@i >_<
    res ~> res o_o {{\n - }} o_o u's username o_o {{ (}} o_o u's role o_o {{) - }} o_o u's status >_<
    i ~> i +_+ 1 >_<
{owo}
jk cmd_output ~> format_command_response res // >_<
";

/// Resolves the `hr` directory regardless of the process working directory.
pub fn default_hr_files_path() -> PathBuf {
    let workspace_rel = PathBuf::from("projects/hr-chat/hr");
    if workspace_rel.is_dir() {
        return workspace_rel;
    }
    let local_rel = PathBuf::from("hr");
    if local_rel.is_dir() {
        return local_rel;
    }
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("hr")
}

fn parse_hr_source(label: &str, source: &str) -> Result<Program, String> {
    let tokens = tokenize(source).map_err(|errors| {
        format!(
            "📋 HR-lang lexer error in {label}: {}",
            errors
                .iter()
                .map(|e| format!("{e}"))
                .collect::<Vec<_>>()
                .join("; ")
        )
    })?;
    parse(tokens).map_err(|errors| {
        format!(
            "📋 HR-lang parser error in {label}: {}",
            errors
                .iter()
                .map(|e| format!("{e}"))
                .collect::<Vec<_>>()
                .join("; ")
        )
    })
}

fn load_and_parse_file(path: &Path) -> Result<Program, String> {
    let source = std::fs::read_to_string(path)
        .map_err(|e| format!("📋 Failed to read '{}': {}", path.display(), e))?;
    parse_hr_source(&path.display().to_string(), &source)
}

fn cached_commands_program(hr_dir: &Path) -> Result<&'static Program, String> {
    COMMANDS_MODULE_CACHE
        .get_or_init(|| load_and_parse_file(&hr_dir.join("commands.hr")))
        .as_ref()
        .map_err(Clone::clone)
}

fn cached_moderation_program(hr_dir: &Path) -> Result<&'static Program, String> {
    MODERATION_MODULE_CACHE
        .get_or_init(|| load_and_parse_file(&hr_dir.join("moderation.hr")))
        .as_ref()
        .map_err(Clone::clone)
}

fn cached_rooms_cmd_program() -> Result<&'static Program, String> {
    ROOMS_COMMAND_PROGRAM_CACHE
        .get_or_init(|| parse_hr_source("rooms_command", ROOMS_COMMAND_SNIPPET))
        .as_ref()
        .map_err(Clone::clone)
}

fn cached_users_cmd_program() -> Result<&'static Program, String> {
    USERS_COMMAND_PROGRAM_CACHE
        .get_or_init(|| parse_hr_source("users_command", USERS_COMMAND_SNIPPET))
        .as_ref()
        .map_err(Clone::clone)
}

fn format_hr_errors(prefix: &str, errors: &[hr_lang::error::HrError]) -> String {
    format!(
        "{prefix}: {}",
        errors
            .iter()
            .map(|e| format!("{e}"))
            .collect::<Vec<_>>()
            .join("; ")
    )
}

/// The HR-lang interpreter engine for the chat platform.
pub struct HrEngine {
    /// Base directory for HR-lang module resolution.
    pub hr_files_path: PathBuf,
}

impl HrEngine {
    /// Creates a new engine pointing at the given directory of .hr files.
    pub fn new(hr_files_path: PathBuf) -> Self {
        Self { hr_files_path }
    }

    /// Runs inline HR-lang source code with the chat state injected into an isolated `Env`.
    pub fn run_hr_code(&self, source: &str, state: &ChatState) -> Result<Vec<String>, String> {
        let program = parse_hr_source("inline", source)?;
        let mut env = Env::new();
        env.set_module_search_path(self.hr_files_path.clone());
        register_bridge_functions_on_env(&mut env, state);
        interpret_with_env(&program, &mut env)
            .map_err(|e| format_hr_errors("📋 HR-lang runtime error", &e))?;
        Ok(env.get_output().to_vec())
    }

    fn init_env_with_module(&self, program: &Program, state: &ChatState) -> Result<Env, String> {
        let mut env = Env::new();
        env.set_module_search_path(self.hr_files_path.clone());
        register_bridge_functions_on_env(&mut env, state);
        load_module_into_env(program, &mut env)
            .map_err(|e| format_hr_errors("📋 HR-lang module load error", &e))?;
        Ok(env)
    }

    /// Evaluates `commands.hr::is_command` with `content` bound as a `Value::Str` argument.
    pub fn check_is_command(&self, content: &str, state: &ChatState) -> Result<bool, String> {
        let program = cached_commands_program(&self.hr_files_path)?;
        let mut env = self.init_env_with_module(program, state)?;
        env.define("msg_content", Value::Str(content.to_string()), false, false);
        let arg = env
            .get("msg_content")
            .cloned()
            .unwrap_or_else(|| Value::Str(content.to_string()));
        match call_function_in_env(&mut env, "is_command", &[arg])
            .map_err(|e| format_hr_errors("📋 HR-lang runtime error", &e))?
        {
            Value::Bool(b) => Ok(b),
            other => Err(format!("Unexpected return from is_command: {other:?}")),
        }
    }

    /// Executes a slash command via cached `commands.hr` AST and `Env` `Value::Str` bindings.
    pub fn execute_slash_command(
        &self,
        cmd: &str,
        args: &str,
        username: &str,
        state: &ChatState,
    ) -> Result<String, String> {
        let program = cached_commands_program(&self.hr_files_path)?;
        let mut env = self.init_env_with_module(program, state)?;
        env.define("cmd_name", Value::Str(cmd.to_string()), false, false);
        env.define("cmd_args", Value::Str(args.to_string()), false, false);
        env.define(
            "sender_username",
            Value::Str(username.to_string()),
            false,
            false,
        );

        match cmd {
            "/help" => {
                let help_msg = call_function_in_env(&mut env, "command_help", &[])
                    .map_err(|e| format_hr_errors("📋 HR-lang runtime error", &e))?;
                let formatted =
                    call_function_in_env(&mut env, "format_command_response", &[help_msg])
                        .map_err(|e| format_hr_errors("📋 HR-lang runtime error", &e))?;
                extract_str(formatted, "format_command_response")
            }
            "/shrug" => {
                let user_val = Value::Str(username.to_string());
                let res = call_function_in_env(&mut env, "process_shrug", &[user_val])
                    .map_err(|e| format_hr_errors("📋 HR-lang runtime error", &e))?;
                extract_str(res, "process_shrug")
            }
            "/tableflip" => {
                let user_val = Value::Str(username.to_string());
                let res = call_function_in_env(&mut env, "process_tableflip", &[user_val])
                    .map_err(|e| format_hr_errors("📋 HR-lang runtime error", &e))?;
                extract_str(res, "process_tableflip")
            }
            "/me" => {
                let call_args = [
                    Value::Str(username.to_string()),
                    Value::Str(args.to_string()),
                ];
                let res = call_function_in_env(&mut env, "process_me_command", &call_args)
                    .map_err(|e| format_hr_errors("📋 HR-lang runtime error", &e))?;
                extract_str(res, "process_me_command")
            }
            "/rooms" => {
                let snippet = cached_rooms_cmd_program()?;
                interpret_with_env(snippet, &mut env)
                    .map_err(|e| format_hr_errors("📋 HR-lang runtime error", &e))?;
                let val = env
                    .get("cmd_output")
                    .cloned()
                    .ok_or_else(|| "Missing cmd_output from /rooms".to_string())?;
                extract_str(val, "/rooms")
            }
            "/users" => {
                let snippet = cached_users_cmd_program()?;
                interpret_with_env(snippet, &mut env)
                    .map_err(|e| format_hr_errors("📋 HR-lang runtime error", &e))?;
                let val = env
                    .get("cmd_output")
                    .cloned()
                    .ok_or_else(|| "Missing cmd_output from /users".to_string())?;
                extract_str(val, "/users")
            }
            _ => {
                let err_msg = call_function_in_env(
                    &mut env,
                    "format_command_error",
                    &[Value::Str(cmd.to_string())],
                )
                .map_err(|e| format_hr_errors("📋 HR-lang runtime error", &e))?;
                let formatted =
                    call_function_in_env(&mut env, "format_command_response", &[err_msg])
                        .map_err(|e| format_hr_errors("📋 HR-lang runtime error", &e))?;
                extract_str(formatted, "format_command_response")
            }
        }
    }

    /// Moderates `content` for `role` via cached `moderation.hr` AST and `Value::Str` bindings.
    pub fn moderate_chat_message(
        &self,
        content: &str,
        role: &str,
        state: &ChatState,
    ) -> Result<String, String> {
        let program = cached_moderation_program(&self.hr_files_path)?;
        let mut env = self.init_env_with_module(program, state)?;
        env.define("msg_content", Value::Str(content.to_string()), false, false);
        env.define("sender_role", Value::Str(role.to_string()), false, false);
        let call_args = [
            Value::Str(content.to_string()),
            Value::Str(role.to_string()),
        ];
        let res = call_function_in_env(&mut env, "moderate_message", &call_args)
            .map_err(|e| format_hr_errors("📋 HR-lang runtime error", &e))?;
        extract_str(res, "moderate_message")
    }
}

fn extract_str(value: Value, fn_name: &str) -> Result<String, String> {
    match value {
        Value::Str(s) => Ok(s),
        other => Err(format!("Expected string from {fn_name}, got {other:?}")),
    }
}

/// Runs an HR-lang source string and captures output lines.
pub fn run_hr_program(source: &str, module_path: &Path) -> Result<Vec<String>, String> {
    let program = parse_hr_source("inline", source)?;
    let mut env = Env::new();
    env.set_module_search_path(module_path.to_path_buf());

    interpret_with_env(&program, &mut env)
        .map_err(|e| format_hr_errors("📋 HR-lang runtime error", &e))?;

    Ok(env.get_output().to_vec())
}

/// Registers isolated per-`Env` bridge functions so concurrent `ChatState` instances never cross-leak.
pub fn register_bridge_functions_on_env(env: &mut Env, state: &ChatState) {
    let user_count = state.users.len() as i64;
    let room_count = state.rooms.len() as i64;
    let message_count = state.messages.len() as i64;

    env.register_bridge_fn("chat_user_count", move |_args: Vec<Value>| {
        Ok(Value::Int(user_count))
    });
    env.register_bridge_fn("chat_room_count", move |_args: Vec<Value>| {
        Ok(Value::Int(room_count))
    });
    env.register_bridge_fn("chat_message_count", move |_args: Vec<Value>| {
        Ok(Value::Int(message_count))
    });

    let room_names: Vec<String> = state.rooms.iter().map(|r| r.name.clone()).collect();
    env.register_bridge_fn("chat_list_rooms", move |_args: Vec<Value>| {
        let arr: Vec<Value> = room_names.iter().map(|n| Value::Str(n.clone())).collect();
        Ok(Value::Array(std::sync::Arc::new(std::sync::Mutex::new(
            arr,
        ))))
    });

    let user_names: Vec<(String, String, String)> = state
        .users
        .iter()
        .map(|u| (u.username.clone(), u.role.to_string(), u.status.to_string()))
        .collect();
    env.register_bridge_fn("chat_list_users", move |_args: Vec<Value>| {
        let arr: Vec<Value> = user_names
            .iter()
            .map(|(name, role, status)| {
                let mut fields = rustc_hash::FxHashMap::default();
                fields.insert("username".to_string(), Value::Str(name.clone()));
                fields.insert("role".to_string(), Value::Str(role.clone()));
                fields.insert("status".to_string(), Value::Str(status.clone()));
                Value::Struct {
                    name: "ChatUser".to_string(),
                    fields,
                }
            })
            .collect();
        Ok(Value::Array(std::sync::Arc::new(std::sync::Mutex::new(
            arr,
        ))))
    });
}

/// Registers bridge functions so standalone HR-lang scripts can query chat state.
pub fn register_bridge_functions(state: &ChatState) {
    let user_count = state.users.len() as i64;
    let room_count = state.rooms.len() as i64;
    let message_count = state.messages.len() as i64;

    rust_bridge::register("chat_user_count", move |_args: Vec<Value>| {
        Ok(Value::Int(user_count))
    });

    rust_bridge::register("chat_room_count", move |_args: Vec<Value>| {
        Ok(Value::Int(room_count))
    });

    rust_bridge::register("chat_message_count", move |_args: Vec<Value>| {
        Ok(Value::Int(message_count))
    });

    // Snapshot room names for HR-lang
    let room_names: Vec<String> = state.rooms.iter().map(|r| r.name.clone()).collect();
    rust_bridge::register("chat_list_rooms", move |_args: Vec<Value>| {
        let arr: Vec<Value> = room_names.iter().map(|n| Value::Str(n.clone())).collect();
        Ok(Value::Array(std::sync::Arc::new(std::sync::Mutex::new(
            arr,
        ))))
    });

    // Snapshot user names for HR-lang
    let user_names: Vec<(String, String, String)> = state
        .users
        .iter()
        .map(|u| (u.username.clone(), u.role.to_string(), u.status.to_string()))
        .collect();
    rust_bridge::register("chat_list_users", move |_args: Vec<Value>| {
        let arr: Vec<Value> = user_names
            .iter()
            .map(|(name, role, status)| {
                let mut fields = rustc_hash::FxHashMap::default();
                fields.insert("username".to_string(), Value::Str(name.clone()));
                fields.insert("role".to_string(), Value::Str(role.clone()));
                fields.insert("status".to_string(), Value::Str(status.clone()));
                Value::Struct {
                    name: "ChatUser".to_string(),
                    fields,
                }
            })
            .collect();
        Ok(Value::Array(std::sync::Arc::new(std::sync::Mutex::new(
            arr,
        ))))
    });
}
