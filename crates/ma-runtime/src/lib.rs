//! Agent execution runtime: dynamic system prompt construction, context compaction,
//! and concurrent model <-> tool execution loop.

pub mod context;
pub mod prompt;
pub mod tool_loop;

pub use context::{compact_messages, estimate_message_tokens, estimate_messages_tokens};
pub use prompt::build_system_prompt;
pub use tool_loop::{run_agent, AgentRunInput, AgentRunResult, AgentToolCallLog, RuntimeObserver};
