//! Wo man bei häufigen Anbietern einen Schlüssel austauscht. Die Schritte in
//! Worten stehen in der Oberfläche unter derselben Kennung.

use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Provider {
    pub id: &'static str,
    pub name: &'static str,
    /// Hier entsteht der neue Schlüssel.
    pub create: &'static str,
    /// Hier wird der alte gesperrt, meist auf derselben Seite.
    pub revoke: &'static str,
}

const fn same(id: &'static str, name: &'static str, page: &'static str) -> Provider {
    Provider {
        id,
        name,
        create: page,
        revoke: page,
    }
}

/// Zu einer Regel aus `security::RULES`. Geprüft am 31.12.2026.
const PROVIDERS: [(&str, Provider); 11] = [
    (
        "AWS-Zugangsschlüssel",
        same(
            "aws",
            "AWS",
            "https://console.aws.amazon.com/iam/home#/security_credentials",
        ),
    ),
    (
        "GitHub-Token",
        same("github", "GitHub", "https://github.com/settings/tokens"),
    ),
    (
        "GitLab-Token",
        same(
            "gitlab",
            "GitLab",
            "https://gitlab.com/-/user_settings/personal_access_tokens",
        ),
    ),
    (
        "Slack-Token",
        same("slack", "Slack", "https://api.slack.com/apps"),
    ),
    (
        "Stripe-Schlüssel",
        same("stripe", "Stripe", "https://dashboard.stripe.com/apikeys"),
    ),
    (
        "Google-API-Schlüssel",
        same(
            "google",
            "Google",
            "https://console.cloud.google.com/apis/credentials",
        ),
    ),
    (
        "Anthropic-Schlüssel",
        same(
            "anthropic",
            "Anthropic",
            "https://platform.claude.com/settings/keys",
        ),
    ),
    (
        "OpenRouter-Schlüssel",
        same(
            "openrouter",
            "OpenRouter",
            "https://openrouter.ai/settings/keys",
        ),
    ),
    (
        "OpenAI-Schlüssel",
        same("openai", "OpenAI", "https://platform.openai.com/api-keys"),
    ),
    (
        "Supabase-Schlüssel",
        same(
            "supabase",
            "Supabase",
            "https://supabase.com/dashboard/project/_/settings/api-keys",
        ),
    ),
    (
        "npm-Token",
        Provider {
            id: "npm",
            name: "npm",
            create: "https://docs.npmjs.com/creating-and-viewing-access-tokens",
            revoke: "https://docs.npmjs.com/revoking-access-tokens",
        },
    ),
];

pub(super) fn provider(rule: &str) -> Option<Provider> {
    PROVIDERS
        .iter()
        .find(|(name, _)| *name == rule)
        .map(|(_, provider)| *provider)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::care::security::rule_names;

    #[test]
    fn jeder_anbieter_gehoert_zu_einer_regel() {
        let rules: Vec<_> = rule_names().collect();
        for (rule, provider) in PROVIDERS {
            assert!(rules.contains(&rule), "{rule}");
            assert!(provider.create.starts_with("https://"));
            assert!(provider.revoke.starts_with("https://"));
        }
        // Ohne eigene Anleitung bleibt nur, wo sich kein Anbieter erkennen lässt.
        let without: Vec<_> = rules.iter().filter(|r| provider(r).is_none()).collect();
        assert_eq!(
            without,
            [&"Privater Schlüssel", &"Zugangsdaten im Klartext"]
        );
    }
}
