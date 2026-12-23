//! The business-automation recipe catalog: data, not code. `recipes.json` is
//! embedded at build time and validated by `catalog()` (and by the tests), so a
//! malformed recipe fails the build's test run instead of a customer's agent.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::OnceLock;

use super::connectors::CONNECTOR_KINDS;

const RAW: &str = include_str!("recipes.json");

/// Action kinds an agent may propose. Every one waits for a human unless the
/// recipe marks internal delivery (`report`) or the org enabled FAQ auto-replies.
pub const ACTION_KINDS: [&str; 4] = ["email_draft", "whatsapp_draft", "crm_update", "report"];
pub const ORG_PROFILES: [&str; 3] = ["doblesaque", "smartcoderlabs", "generic"];
const SCHEDULE_KINDS: [&str; 4] = ["manual", "interval", "daily", "weekly"];
const AREAS: [&str; 5] = ["finanzas", "ventas", "servicio", "operaciones", "gerencia"];
const EXTRA_AREAS: [&str; 1] = ["personas"];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Catalog {
    pub version: i64,
    pub source: String,
    pub golden_rule: String,
    pub profiles: BTreeMap<String, Profile>,
    pub recipes: Vec<Recipe>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Profile {
    pub name: String,
    pub description: String,
    pub copy_rules: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Schedule {
    pub kind: String,
    pub expression: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Kpi {
    pub key: String,
    pub label: String,
    pub unit: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Recipe {
    pub key: String,
    pub number: u32,
    pub title_es: String,
    pub area: String,
    pub summary: String,
    /// Required connectors. `a|b` means either one is enough.
    pub needs: Vec<String>,
    #[serde(default)]
    pub optional: Vec<String>,
    pub org_profiles: Vec<String>,
    /// Profiles where the recipe exists but is not offered, with the reason.
    #[serde(default)]
    pub profile_availability: BTreeMap<String, String>,
    pub default_schedule: Schedule,
    #[serde(default)]
    pub web_research: bool,
    pub inputs: BTreeMap<String, serde_json::Value>,
    #[serde(default)]
    pub reads: BTreeMap<String, serde_json::Value>,
    pub instructions: String,
    #[serde(default)]
    pub profile_notes: BTreeMap<String, String>,
    pub actions: Vec<String>,
    #[serde(default)]
    pub internal_auto_deliver: bool,
    #[serde(default)]
    pub auto_reply_supported: bool,
    pub kpis: Vec<Kpi>,
}

impl Recipe {
    /// Whether `connected` (the connector kinds an agent has) satisfies `needs`.
    pub fn missing_needs(&self, connected: &[&str]) -> Vec<String> {
        self.needs
            .iter()
            .filter(|need| !need.split('|').any(|kind| connected.contains(&kind)))
            .cloned()
            .collect()
    }
}

/// The validated catalog. Panics only if the embedded JSON is invalid, which
/// `catalog_is_valid` catches in CI before it can ship.
pub fn catalog() -> &'static Catalog {
    static CATALOG: OnceLock<Catalog> = OnceLock::new();
    CATALOG.get_or_init(|| {
        let catalog = parse(RAW).expect("embedded business recipe catalog must parse");
        validate(&catalog).expect("embedded business recipe catalog must be valid");
        catalog
    })
}

pub fn recipe(key: &str) -> Option<&'static Recipe> {
    catalog().recipes.iter().find(|recipe| recipe.key == key)
}

pub fn parse(raw: &str) -> anyhow::Result<Catalog> {
    Ok(serde_json::from_str(raw)?)
}

pub fn validate(catalog: &Catalog) -> anyhow::Result<()> {
    for profile in ORG_PROFILES {
        if !catalog.profiles.contains_key(profile) {
            anyhow::bail!("missing profile {profile}");
        }
    }
    let mut keys = std::collections::BTreeSet::new();
    let mut numbers = std::collections::BTreeSet::new();
    for recipe in &catalog.recipes {
        let at = |what: &str| anyhow::anyhow!("recipe {}: {what}", recipe.key);
        if recipe.key.is_empty()
            || !recipe
                .key
                .chars()
                .all(|c| c.is_ascii_lowercase() || c == '_')
            || !keys.insert(recipe.key.clone())
        {
            return Err(at("invalid or duplicate key"));
        }
        if !numbers.insert(recipe.number) {
            return Err(at("duplicate number"));
        }
        if recipe.title_es.trim().is_empty()
            || recipe.summary.trim().is_empty()
            || recipe.instructions.trim().len() < 40
        {
            return Err(at("title, summary and instructions are required"));
        }
        if !AREAS.contains(&recipe.area.as_str()) && !EXTRA_AREAS.contains(&recipe.area.as_str()) {
            return Err(at("unknown area"));
        }
        for need in recipe.needs.iter().chain(recipe.optional.iter()) {
            if need.split('|').any(|kind| !CONNECTOR_KINDS.contains(&kind)) {
                return Err(at("unknown connector kind"));
            }
        }
        for kind in recipe.reads.keys() {
            if kind != "knowledge" && !CONNECTOR_KINDS.contains(&kind.as_str()) {
                return Err(at("unknown read source"));
            }
        }
        if recipe.org_profiles.is_empty()
            || recipe
                .org_profiles
                .iter()
                .chain(recipe.profile_availability.keys())
                .chain(recipe.profile_notes.keys())
                .any(|profile| !ORG_PROFILES.contains(&profile.as_str()))
        {
            return Err(at("unknown org profile"));
        }
        if recipe
            .actions
            .iter()
            .any(|kind| !ACTION_KINDS.contains(&kind.as_str()))
        {
            return Err(at("unknown action kind"));
        }
        if recipe.internal_auto_deliver && recipe.actions.iter().any(|kind| kind != "report") {
            return Err(at(
                "only internal reports may be delivered without approval",
            ));
        }
        if recipe.auto_reply_supported && recipe.actions != ["whatsapp_draft"] {
            return Err(at("auto-reply is only for WhatsApp FAQ recipes"));
        }
        let schedule = &recipe.default_schedule;
        if !SCHEDULE_KINDS.contains(&schedule.kind.as_str()) {
            return Err(at("unknown schedule kind"));
        }
        if schedule.kind != "manual" {
            crate::automation::scheduler::next_occurrence(
                &schedule.kind,
                schedule.expression.as_deref(),
                "America/Bogota",
                chrono::Utc::now(),
            )
            .map_err(|_| at("invalid default schedule"))?;
        }
        if recipe.kpis.is_empty() {
            return Err(at(
                "the guide says measure before enabling: at least one KPI",
            ));
        }
        for (name, input) in &recipe.inputs {
            if !matches!(
                input.get("type").and_then(|v| v.as_str()),
                Some("string" | "text" | "integer")
            ) || input
                .get("label")
                .and_then(|v| v.as_str())
                .is_none_or(|v| v.trim().is_empty())
            {
                return Err(at(&format!("input {name} needs a type and a label")));
            }
        }
    }
    if catalog.recipes.len() != 12 {
        anyhow::bail!(
            "the guide has 12 recipes, the catalog has {}",
            catalog.recipes.len()
        );
    }
    Ok(())
}

/// Whether a recipe is offered for an org profile (and why not, when it isn't).
pub fn available_for(recipe: &Recipe, profile: &str) -> Result<(), String> {
    if recipe.org_profiles.iter().any(|value| value == profile) {
        return Ok(());
    }
    Err(recipe
        .profile_availability
        .get(profile)
        .cloned()
        .unwrap_or_else(|| "Esta receta no aplica a este tipo de empresa.".into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_is_valid() {
        let catalog = catalog();
        assert_eq!(catalog.recipes.len(), 12);
        for (index, recipe) in catalog.recipes.iter().enumerate() {
            assert_eq!(
                recipe.number as usize,
                index + 1,
                "{} is out of order",
                recipe.key
            );
        }
    }

    #[test]
    fn every_outward_recipe_needs_a_channel_it_can_send_through() {
        for recipe in &catalog().recipes {
            let channels: Vec<&str> = recipe
                .needs
                .iter()
                .chain(recipe.optional.iter())
                .flat_map(|need| need.split('|'))
                .collect();
            if recipe.actions.iter().any(|kind| kind == "email_draft") {
                assert!(
                    channels.iter().any(|k| matches!(*k, "gmail" | "resend")),
                    "{}",
                    recipe.key
                );
            }
            if recipe.actions.iter().any(|kind| kind == "whatsapp_draft") {
                assert!(channels.contains(&"whatsapp_kapso"), "{}", recipe.key);
            }
            if recipe.actions.iter().any(|kind| kind == "crm_update") {
                assert!(channels.contains(&"twenty_crm"), "{}", recipe.key);
            }
        }
    }

    #[test]
    fn pedidos_foto_is_not_offered_to_doblesaque_and_says_why() {
        let recipe = recipe("pedidos_foto").unwrap();
        let reason = available_for(recipe, "doblesaque").unwrap_err();
        assert!(reason.contains("POS"));
        assert!(available_for(recipe, "smartcoderlabs").is_ok());
    }

    #[test]
    fn doblesaque_copy_rules_carry_whatsapp_tagline_and_paid_ai() {
        let rules = catalog().profiles["doblesaque"].copy_rules.join("\n");
        assert!(rules.contains("+57 311 3076563"));
        assert!(rules.contains("Tu club en una sola app."));
        assert!(rules.contains("complemento pago"));
    }

    #[test]
    fn needs_accept_alternatives() {
        let recipe = recipe("cierre_mes").unwrap();
        assert_eq!(
            recipe.missing_needs(&["twenty_crm", "resend"]),
            Vec::<String>::new()
        );
        assert_eq!(
            recipe.missing_needs(&["twenty_crm"]),
            vec!["gmail|resend".to_string()]
        );
    }

    #[test]
    fn invalid_catalogs_are_rejected() {
        let mut bad = catalog().clone();
        bad.recipes[0].actions = vec!["send_money".into()];
        assert!(validate(&bad).is_err());
        let mut bad = catalog().clone();
        bad.recipes[0].needs = vec!["fax".into()];
        assert!(validate(&bad).is_err());
        let mut bad = catalog().clone();
        bad.recipes[2].internal_auto_deliver = true;
        assert!(
            validate(&bad).is_err(),
            "outward drafts can never skip approval"
        );
        let mut bad = catalog().clone();
        bad.recipes[0].default_schedule = Schedule {
            kind: "weekly".into(),
            expression: Some("LUN 7".into()),
        };
        assert!(validate(&bad).is_err());
        let mut bad = catalog().clone();
        bad.recipes[0].kpis.clear();
        assert!(validate(&bad).is_err());
        let mut bad = catalog().clone();
        bad.recipes.pop();
        assert!(validate(&bad).is_err());
    }
}
