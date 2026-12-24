//! Where each AI provider keeps what is sent to it, for showing beside a
//! connection. Taken from each company's published terms as of 2026; terms
//! change, so the settings page says to check them before trusting a
//! provider with private code. Providers missing here get no claim at all.

pub struct DataDestination {
    /// Where the prompts are handled, or "your computer" for local models.
    pub place: &'static str,
    /// What the provider's terms say happens to prompts.
    pub data: &'static str,
}

/// Looks a provider up by its name as noah shows it.
pub fn data_destination(provider_name: &str) -> Option<DataDestination> {
    let (place, data) = match provider_name {
        "Ollama" | "LM Studio" | "llama.cpp" => (
            "your computer",
            "models run here; nothing you type leaves this machine",
        ),
        "OpenAI" => (
            "United States",
            "API prompts aren't used for training by default; kept up to 30 days for abuse checks",
        ),
        "Anthropic" => (
            "United States",
            "API prompts aren't used for training by default",
        ),
        "Google AI" => (
            "United States",
            "paid use isn't used for training; free-tier prompts may be read and used to improve Google's models",
        ),
        "Mistral" => (
            "France",
            "the free tier trains on prompts unless you opt out under privacy settings",
        ),
        "DeepSeek" => (
            "China",
            "prompts are stored on servers in China under Chinese law",
        ),
        "OpenRouter" => (
            "United States",
            "passes prompts to each model's own company, which may store or train on them; opt out in your account settings",
        ),
        "Groq" => (
            "United States",
            "doesn't train on prompts; keeps error logs up to 30 days, which you can turn off",
        ),
        "Venice" => (
            "United States",
            "says it doesn't store prompts on its servers",
        ),
        name if name.ends_with("(China)")
            || matches!(
                name,
                "Z.ai"
                    | "Zhipu GLM"
                    | "Baichuan"
                    | "Baidu Qianfan"
                    | "StepFun"
                    | "Tencent Hunyuan"
                    | "Volcengine Ark (Doubao)"
            ) =>
        {
            (
                "China",
                "prompts are handled on servers in China under Chinese law",
            )
        }
        _ => return None,
    };
    Some(DataDestination { place, data })
}
