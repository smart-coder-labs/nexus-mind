#!/usr/bin/env python3
"""Create the recommended business-automation agents for one organization.

Every agent is created DISABLED and without connections: the owner then opens
Factory → Automatizaciones, connects what each recipe needs, writes the
baseline and turns it on (the wizard does the rest). Running the script twice
does not duplicate agents (an existing name is skipped).

Usage:
  NEXUSMIND_URL=https://api.example.com NEXUSMIND_API_KEY=nm_... \
    python3 scripts/seed-business-automations.py doblesaque
  python3 scripts/seed-business-automations.py smartcoderlabs --dry-run

The API key must belong to an admin of the target organization (the org comes
from the key, never from this script).
"""

import json
import os
import sys
import urllib.error
import urllib.request

# Recipes recommended per company (keys from apps/backend/src/automation/business/recipes.json).
RECOMMENDED = {
    "doblesaque": [
        "calificar_leads", "prospectos", "clientes_dormidos", "propuestas",
        "atencion_whatsapp", "cierre_mes", "facturas_proveedor", "pronostico",
        "informe_lunes", "rrhh_respuestas", "gastos_equipo",
    ],
    "smartcoderlabs": [
        "calificar_leads", "prospectos", "propuestas", "clientes_dormidos",
        "atencion_whatsapp", "cierre_mes", "facturas_proveedor", "pronostico",
        "informe_lunes", "pedidos_foto", "rrhh_respuestas", "gastos_equipo",
    ],
}


def call(method, path, body=None):
    url = os.environ["NEXUSMIND_URL"].rstrip("/") + path
    data = json.dumps(body).encode() if body is not None else None
    request = urllib.request.Request(url, data=data, method=method, headers={
        "Authorization": "Bearer " + os.environ["NEXUSMIND_API_KEY"],
        "Content-Type": "application/json",
    })
    with urllib.request.urlopen(request, timeout=30) as response:
        return json.loads(response.read() or b"null")


def main():
    args = [a for a in sys.argv[1:] if not a.startswith("--")]
    dry = "--dry-run" in sys.argv
    if len(args) != 1 or args[0] not in RECOMMENDED:
        sys.exit("usage: seed-business-automations.py doblesaque|smartcoderlabs [--dry-run]")
    profile = args[0]
    if not dry and not (os.environ.get("NEXUSMIND_URL") and os.environ.get("NEXUSMIND_API_KEY")):
        sys.exit("set NEXUSMIND_URL and NEXUSMIND_API_KEY (an admin key of the target org)")
    catalog = json.load(open(os.path.join(os.path.dirname(__file__), "..", "apps", "backend", "src", "automation", "business", "recipes.json")))
    recipes = {r["key"]: r for r in catalog["recipes"]}
    existing = set() if dry else {a["name"] for a in call("GET", "/v1/autonomous-agents")}
    budgets = {"wall_time_seconds": 900, "max_attempts": 1, "max_cost_usd": 3, "max_definition_concurrency": 1, "max_organization_concurrency": 4}
    for key in RECOMMENDED[profile]:
        recipe = recipes[key]
        name = f"{recipe['number']}. {recipe['title_es']}"
        if name in existing:
            print(f"= {name} (ya existe)")
            continue
        inputs = {k: v["default"] for k, v in recipe["inputs"].items() if v.get("default") not in (None, "")}
        body = {
            "name": name,
            "description": recipe["summary"],
            "template_key": "business_automation",
            "config": {"recipe": key, "org_profile": profile, "inputs": inputs, "approval_required": True},
            "budgets": budgets,
        }
        if dry:
            print(f"+ {name}")
            continue
        try:
            call("POST", "/v1/autonomous-agents", body)
            print(f"+ {name} (apagado: conéctalo y actívalo en Factory → Automatizaciones)")
        except urllib.error.HTTPError as error:
            print(f"! {name}: HTTP {error.code} {error.read().decode()[:200]}")


if __name__ == "__main__":
    main()
