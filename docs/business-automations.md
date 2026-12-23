# Automatizaciones de negocio en NexusMind

Guía paso a paso, sin tecnicismos, para encender las 12 automatizaciones de la guía «12 automatizaciones de IA para dueños y gerentes» en **DobleSaque** y en **Smart Coder Labs**.

> **Regla de oro:** nada que salga de la empresa se envía sin que una persona lo apruebe. Los agentes leen datos y preparan borradores; tú decides qué sale.

---

## 0. Antes de empezar (una sola vez, lo hace quien administra el servidor)

1. **Crear las dos organizaciones** (necesita la clave de superusuario de NexusMind):
   - Entra al backoffice de NexusMind con la clave de superusuario → *Organizaciones* → *Nueva*.
   - Crea **DobleSaque** (slug `doblesaque`) y **Smart Coder Labs** (slug `smartcoderlabs`), cada una con el correo de su administrador.
   - Alternativa por API: `POST /v1/orgs` con `{org_name, org_slug, admin_email, admin_name}` y la clave de superusuario.
2. **Gmail** (solo si alguna receta usa Gmail): en Google Cloud crea un cliente OAuth tipo «Aplicación web», autoriza la URL de retorno
   `https://<tu-api>/v1/business-automations/gmail/callback` y define en el servidor:
   - `GOOGLE_OAUTH_CLIENT_ID`
   - `GOOGLE_OAUTH_CLIENT_SECRET`
   - `PUBLIC_API_BASE_URL` (la URL pública de la API)

   Si falta alguna, la tarjeta de Gmail dice exactamente cuál.
3. El servidor debe tener la clave de cifrado configurada (sin ella no se guardan secretos).

---

## 1. Conectar (cada organización, con clicks)

Entra al admin de NexusMind con el usuario administrador de la organización → **Factory → Automatizaciones**. Arriba a la derecha elige la empresa (DobleSaque o Smart Coder Labs). En la sección **1. Conexiones**:

| Conexión | Qué haces | De dónde sale el dato |
|---|---|---|
| **Gmail** | Pulsa *Conectar Gmail*, elige la cuenta y acepta. Vuelve y pulsa *Actualizar*. | Tu cuenta de Google. Solo pedimos leer correos y crear borradores. |
| **WhatsApp (Kapso)** | *Conectar* → pega la API key y el *Phone number ID* → *Guardar y probar*. | Kapso: *Integrations → API keys*; el ID en *WhatsApp → Phone numbers*. |
| **Twenty CRM** | *Conectar* → URL de tu Twenty + API key → *Guardar y probar*. | Twenty: *Settings → APIs & Webhooks*. |
| **Backoffice DobleSaque** (solo DobleSaque) | *Conectar* → URL MCP + clave → *Guardar y probar*. La prueba muestra las herramientas de lectura disponibles. | Backoffice DobleSaque: *Automatizaciones → Conectar NexusMind*. |
| **Resend** (correo, alternativa a Gmail) | *Conectar* → API key (`re_…`) + remitente → *Guardar y probar*. | Resend: *API Keys* (permiso *Sending access*). |
| **Slack** (para informes internos) | *Conectar* → pega el *Incoming Webhook*. | Slack: crea un webhook para el canal de administradores. |

Cada tarjeta muestra **Conectado** en verde y un botón **Probar conexión**. Las claves se guardan cifradas y nadie puede volver a verlas.

---

## 2. Encender una receta (5 pasos)

En **2. Recetas** pulsa **Configurar** en la que quieras:

1. **Elegir receta** — qué hace, qué propone y las reglas de redacción de tu empresa.
2. **Conectar** — check verde por cada conexión que necesita. Si falta una, conéctala arriba y vuelve.
3. **Línea base** — llena los datos de la receta y **mide cómo estás hoy** (al menos un indicador). Sin línea base no se activa: así sabrás si sirvió.
4. **Horario** — en palabras: «Todos los días», «Algunos días de la semana» (elige los días y la hora), «Cada cierto tiempo» o «Solo cuando yo lo pida».
5. **Revisar y activar** — pulsa **Crear y activar**. Si algo falta, te dice qué.

### Recetas recomendadas

| # | Receta | DobleSaque | Smart Coder Labs | Necesita |
|---|---|---|---|---|
| 1 | Facturas de proveedores | ✅ | ✅ | Gmail |
| 2 | Gastos del equipo | ✅ | ✅ | Gmail |
| 3 | Cierre de mes y cartera | ✅ | ✅ | Twenty + Gmail o Resend |
| 4 | Calificar leads | ✅ | ✅ | Twenty |
| 5 | Prospección personalizada | ✅ | ✅ | Gmail o Resend |
| 6 | Clientes dormidos | ✅ (con backoffice) | ✅ | Twenty o backoffice + un canal |
| 7 | Propuestas | ✅ | ✅ | Twenty |
| 8 | Atención por WhatsApp | ✅ | ✅ | WhatsApp (Kapso) |
| 9 | Pedidos a partir de una foto | — vive en el POS de DobleSaque | ✅ | WhatsApp o Gmail |
| 10 | Pronóstico de caja y ventas | ✅ | ✅ | Twenty o backoffice |
| 11 | Respuestas internas (políticas) | ✅ | ✅ | Memoria de NexusMind |
| 12 | Informe del lunes | ✅ | ✅ | Twenty o backoffice |

Para DobleSaque, todo borrador a clientes termina con «💬 Escríbenos por WhatsApp: +57 311 3076563», usa el eslogan «Tu club en una sola app.» y nunca dice que la IA está incluida en todos los planes (es un complemento pago). El servidor lo aplica aunque el modelo lo olvide.

---

## 3. Aprobar

**Factory → Aprobaciones** muestra lo pendiente: correos, WhatsApp, cambios en el CRM e informes.

- Lee el borrador, **edítalo** si quieres (para, asunto, mensaje; en el CRM, el cambio exacto).
- **Aprobar y enviar** lo envía en ese momento (Gmail: crea el borrador y lo envía; Resend; WhatsApp por Kapso; Twenty).
- **Rechazar** lo descarta. Todo queda en el historial con quién decidió y cuándo.
- Si falla (por ejemplo, la clave venció), queda en *Falló* con el motivo y puedes **Reintentar**.

Excepciones opcionales (apagadas por defecto):
- **Informes internos** (recetas 10–12): pueden entregarse solos al Slack y a los correos de administradores que escribiste. Nunca a clientes.
- **WhatsApp solo FAQ** (receta 8): responder sin aprobación únicamente lo que está literalmente en la FAQ. No recomendado al empezar.

---

## Opcional: crear todos los agentes de una vez

```bash
NEXUSMIND_URL=https://<tu-api> NEXUSMIND_API_KEY=<clave admin de la org> \
  python3 scripts/seed-business-automations.py doblesaque      # o smartcoderlabs
```

Crea los agentes recomendados **apagados** y sin conexiones. Luego, en *Factory → Agentes*, edita cada uno para elegir conexiones, línea base y horario, o usa el asistente de *Automatizaciones* (recomendado).
