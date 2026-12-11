use serde_json::Value;

/// One argument a prompt accepts, as listed by `prompts/list`.
pub struct PromptArgument {
    pub name: &'static str,
    pub description: &'static str,
    pub required: bool,
}

/// A prompt template: `prompts/get` returns its message as a single user message.
pub trait Prompt: Send + Sync {
    fn name(&self) -> &'static str;

    fn title(&self) -> &'static str;

    fn description(&self) -> &'static str;

    fn arguments(&self) -> Vec<PromptArgument>;

    /// Build the message from the request's `arguments` (an object, `{}` when absent).
    fn message(&self, arguments: &Value) -> String;
}
