import { useState } from 'react'
import { useMutation, useQueryClient } from '@tanstack/react-query'
import { CheckCircle2, ExternalLink, Plug, X } from 'lucide-react'
import type { NexusMindClient } from '../../../api/client'
import { Badge } from '../../../components/ui/Badge'
import { Button } from '../../../components/ui/Button'
import { Input } from '../../../components/ui/Input'
import { Modal, ModalContent, ModalDescription, ModalFooter, ModalHeader, ModalTitle } from '../../../components/ui/Modal'
import type { AutonomousAgentConnector, BusinessConnectorKindInfo, BusinessRecipeCatalog, ConnectorTestResult } from '../../../types'
import { Field, InlineAlert, PANEL_CLASS } from '../govern/ui'
import { errorCopy } from './copy'

type ApiError = Error & { code?: string }

/** One card per connector kind: connected (green check), test, connect. */
export function ConnectorPanel({
  client,
  catalog,
  connectors,
  canManage,
}: {
  client: NexusMindClient
  catalog: BusinessRecipeCatalog
  connectors: AutonomousAgentConnector[]
  canManage: boolean
}) {
  const [connecting, setConnecting] = useState<BusinessConnectorKindInfo | null>(null)
  const [tests, setTests] = useState<Record<string, ConnectorTestResult>>({})
  const [gmailError, setGmailError] = useState('')
  const queryClient = useQueryClient()

  const test = useMutation({
    mutationFn: (id: string) => client.testAutonomousAgentConnector(id),
    onSuccess: (result, id) => {
      setTests(prev => ({ ...prev, [id]: result }))
      void queryClient.invalidateQueries({ queryKey: ['autonomous-connectors'] })
    },
    onError: (error: ApiError, id) => setTests(prev => ({ ...prev, [id]: { ok: false, error: error.code ?? error.message } })),
  })

  const connectGmail = async () => {
    setGmailError('')
    try {
      const { url } = await client.gmailAuthorize()
      window.open(url, '_blank', 'noopener')
    } catch (error) {
      setGmailError((error as ApiError).message)
    }
  }

  return (
    <div className="grid gap-3 sm:grid-cols-2 xl:grid-cols-3">
      {catalog.connector_kinds.map(kind => {
        const connected = connectors.filter(connector => connector.kind === kind.kind)
        const oauthMissing = kind.kind === 'gmail' && !catalog.gmail.configured
        return (
          <article key={kind.kind} className={PANEL_CLASS} aria-label={kind.label}>
            <div className="flex items-start justify-between gap-2">
              <h3 className="text-sm font-semibold text-text-primary">{kind.label}</h3>
              {connected.length ? (
                <Badge variant="success" size="sm">
                  <CheckCircle2 className="mr-1 inline h-3.5 w-3.5" aria-hidden="true" />
                  Conectado
                </Badge>
              ) : (
                <Badge variant="default" size="sm">Sin conectar</Badge>
              )}
            </div>
            <p className="mt-1.5 text-[12px] leading-normal text-text-tertiary">{kind.help}</p>
            {connected.map(connector => {
              const result = tests[connector.id]
              return (
                <div key={connector.id} className="mt-3 rounded-md border border-border-primary px-3 py-2 text-[13px]">
                  <div className="flex flex-wrap items-center justify-between gap-2">
                    <span className="min-w-0 truncate text-text-primary">{connector.name}</span>
                    <Button size="sm" variant="secondary" loading={test.isPending && test.variables === connector.id} onClick={() => test.mutate(connector.id)}>
                      Probar conexión
                    </Button>
                  </div>
                  {result && (
                    <p role="status" className={result.ok ? 'mt-1.5 text-status-success' : 'mt-1.5 text-status-error'}>
                      {result.ok ? result.detail : errorCopy(result.error)}
                    </p>
                  )}
                  {result?.read_only_tools && result.read_only_tools.length > 0 && (
                    <p className="mt-1 text-[12px] text-text-tertiary">Herramientas de lectura: {result.read_only_tools.join(', ')}</p>
                  )}
                </div>
              )
            })}
            {oauthMissing && (
              <p className="mt-3 text-[12px] text-text-secondary">
                Falta configurar el servidor. El administrador de NexusMind debe definir{' '}
                <code className="text-text-primary">{catalog.gmail.missing_env.join(', ')}</code> y autorizar en Google la URL de retorno{' '}
                <code className="text-text-primary">{'{PUBLIC_API_BASE_URL}'}{catalog.gmail.redirect_path}</code>.
              </p>
            )}
            {canManage && (
              <div className="mt-3">
                {kind.how === 'oauth' ? (
                  <Button size="sm" variant={connected.length ? 'secondary' : 'primary'} disabled={oauthMissing} leftIcon={<ExternalLink className="h-4 w-4" />} onClick={() => void connectGmail()}>
                    {connected.length ? 'Reconectar Gmail' : 'Conectar Gmail'}
                  </Button>
                ) : (
                  <Button size="sm" variant={connected.length ? 'secondary' : 'primary'} leftIcon={<Plug className="h-4 w-4" />} onClick={() => setConnecting(kind)}>
                    {connected.length ? 'Agregar otra' : 'Conectar'}
                  </Button>
                )}
                {kind.kind === 'gmail' && gmailError && <InlineAlert className="mt-2">{gmailError}</InlineAlert>}
                {kind.kind === 'gmail' && connected.length === 0 && !oauthMissing && (
                  <p className="mt-2 text-[12px] text-text-tertiary">Se abre Google en otra pestaña. Al terminar, vuelve aquí y pulsa «Actualizar».</p>
                )}
              </div>
            )}
          </article>
        )
      })}
      <ConnectModal client={client} kind={connecting} onClose={() => setConnecting(null)} />
    </div>
  )
}

function ConnectModal({ client, kind, onClose }: { client: NexusMindClient; kind: BusinessConnectorKindInfo | null; onClose: () => void }) {
  const [values, setValues] = useState<Record<string, string>>({})
  const [name, setName] = useState('')
  const queryClient = useQueryClient()
  const save = useMutation({
    mutationFn: async () => {
      if (!kind) throw new Error('missing kind')
      const metadata: Record<string, unknown> = {}
      for (const field of kind.fields) if (!field.secret) metadata[field.key] = (values[field.key] ?? '').trim()
      const connector = await client.putAutonomousAgentConnector({
        kind: kind.kind,
        name: name.trim() || kind.label,
        secret: (values.secret ?? '').trim(),
        metadata,
        scopes: kind.kind === 'slack' ? ['chat:write'] : [],
      })
      return client.testAutonomousAgentConnector(connector.id)
    },
    onSuccess: () => {
      void queryClient.invalidateQueries({ queryKey: ['autonomous-connectors'] })
    },
  })
  const close = () => {
    setValues({})
    setName('')
    save.reset()
    onClose()
  }
  const complete = !!kind && kind.fields.every(field => (values[field.key] ?? '').trim().length > 0)
  return (
    <Modal open={kind !== null} onOpenChange={open => { if (!open) close() }} size="md">
      {kind && (
        <>
          <ModalHeader className="flex items-start justify-between gap-3">
            <div className="min-w-0">
              <ModalTitle>Conectar {kind.label}</ModalTitle>
              <ModalDescription>{kind.help}</ModalDescription>
            </div>
            <Button size="sm" variant="ghost" aria-label="Cerrar" leftIcon={<X className="h-4 w-4" />} onClick={close} />
          </ModalHeader>
          <ModalContent className="space-y-4">
            <Field id="connector-name" label="Nombre para reconocerla" hint="Por ejemplo «WhatsApp ventas».">
              <Input id="connector-name" inputSize="sm" value={name} onChange={event => setName(event.target.value)} placeholder={kind.label} />
            </Field>
            {kind.fields.map(field => (
              <Field key={field.key} id={`connector-${field.key}`} label={field.label} hint={field.secret ? 'Se guarda cifrada y nadie puede volver a verla.' : undefined}>
                <Input
                  id={`connector-${field.key}`}
                  inputSize="sm"
                  type={field.secret ? 'password' : 'text'}
                  autoComplete="off"
                  value={values[field.key] ?? ''}
                  placeholder={field.placeholder}
                  onChange={event => setValues(prev => ({ ...prev, [field.key]: event.target.value }))}
                />
              </Field>
            ))}
            {save.isError && <InlineAlert>{errorCopy((save.error as ApiError).code) || (save.error as Error).message}</InlineAlert>}
            {save.data && (
              <p role="status" className={save.data.ok ? 'text-sm text-status-success' : 'text-sm text-status-error'}>
                {save.data.ok ? `Listo. ${save.data.detail ?? ''}` : `Se guardó, pero la prueba falló: ${errorCopy(save.data.error)}`}
              </p>
            )}
          </ModalContent>
          <ModalFooter className="flex justify-end gap-2">
            <Button variant="ghost" onClick={close}>{save.data ? 'Cerrar' : 'Cancelar'}</Button>
            {!save.data?.ok && (
              <Button variant="primary" disabled={!complete} loading={save.isPending} onClick={() => save.mutate()}>
                Guardar y probar
              </Button>
            )}
          </ModalFooter>
        </>
      )}
    </Modal>
  )
}
