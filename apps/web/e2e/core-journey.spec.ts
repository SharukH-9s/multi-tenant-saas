import AxeBuilder from '@axe-core/playwright'
import { expect, test, type Page } from '@playwright/test'

const LIVE_API = process.env.E2E_LIVE_API === '1'

async function assertNoSeriousA11yViolations(page: Page) {
  const accessibility = await new AxeBuilder({ page }).analyze()
  const serious = accessibility.violations.filter((violation) =>
    ['critical', 'serious'].includes(violation.impact ?? ''),
  )
  expect(serious, JSON.stringify(serious, null, 2)).toEqual([])
}

async function assertNoTokensInWebStorage(page: Page) {
  const storageValues = await page.evaluate(() => ({
    local: Object.entries(localStorage),
    session: Object.entries(sessionStorage),
  }))
  for (const [k, v] of [...storageValues.local, ...storageValues.session]) {
    const combined = `${k}:${v}`.toLowerCase()
    expect(combined).not.toContain('token')
    expect(combined).not.toContain('bearer')
    expect(combined).not.toContain('eyj')
  }
}

interface MockDoc {
  id: string
  title: string
  original_filename: string
  content_hash: string
  mime_type: string
  size_bytes: number
  status: 'pending' | 'processing' | 'retry_scheduled' | 'ready' | 'failed'
  chunk_count: number
  uploaded_by: string | null
  failure_code: string | null
  created_at: string
  updated_at: string
}

async function installMockBackend(page: Page) {
  let signedIn = false
  const memberships: Array<{
    tenant_id: string
    slug: string
    name: string
    role: 'owner' | 'admin' | 'member' | 'viewer'
  }> = [
      {
        tenant_id: 'tenant-viewer',
        slug: 'readonly-org',
        name: 'ReadOnly Org',
        role: 'viewer',
      },
    ]
  const docsByTenant = new Map<string, MockDoc[]>([
    [
      'tenant-viewer',
      [
        {
          id: 'doc-viewer-1',
          title: 'Viewer Reference Manual',
          original_filename: 'manual.txt',
          content_hash: 'viewer-hash',
          mime_type: 'text/plain',
          size_bytes: 256,
          status: 'ready',
          chunk_count: 1,
          uploaded_by: 'other-user',
          failure_code: null,
          created_at: '2026-01-01T00:00:00Z',
          updated_at: '2026-01-01T00:00:00Z',
        },
      ],
    ],
  ])
  let askCount = 0
  const convsByTenant = new Map<
    string,
    Array<{
      id: string
      title: string
      has_summary: boolean
      summary_up_to_seq: number
      next_seq: number
      created_at: string
      updated_at: string
    }>
  >()
  const msgsByConv = new Map<
    string,
    Array<{
      id: string
      seq: number
      role: 'user' | 'assistant'
      content: string
      citations: Array<Record<string, unknown>>
      retrieval_mode: 'hybrid' | 'lexical_only' | null
      model: string | null
      finish_reason: string | null
      usage: Record<string, unknown> | null
      created_at: string
    }>
  >()

  await page.route('**/api/v1/**', async (route) => {
    const req = route.request()
    const url = new URL(req.url())
    const path = url.pathname
    const method = req.method()

    if (path === '/api/v1/auth/register' && method === 'POST') {
      await route.fulfill({
        status: 201,
        contentType: 'application/json',
        body: JSON.stringify({
          id: 'user-e2e',
          email: 'e2e@example.com',
          created_at: '2026-01-01T00:00:00Z',
        }),
      })
      return
    }

    if (path === '/api/v1/auth/login' && method === 'POST') {
      signedIn = true
      await route.fulfill({
        status: 200,
        contentType: 'application/json',
        body: JSON.stringify({
          access_token: 'mock-access-token',
          token_type: 'Bearer',
          expires_in: 900,
        }),
      })
      return
    }

    if (path === '/api/v1/auth/refresh' && method === 'POST') {
      if (!signedIn) {
        await route.fulfill({ status: 401, body: '' })
        return
      }
      await route.fulfill({
        status: 200,
        contentType: 'application/json',
        body: JSON.stringify({
          access_token: 'mock-refreshed-token',
          token_type: 'Bearer',
          expires_in: 900,
        }),
      })
      return
    }

    if (path === '/api/v1/auth/logout' && method === 'POST') {
      signedIn = false
      await route.fulfill({ status: 204, body: '' })
      return
    }

    if (path === '/api/v1/auth/me' && method === 'GET') {
      if (!signedIn) {
        await route.fulfill({ status: 401, body: '' })
        return
      }
      await route.fulfill({
        status: 200,
        contentType: 'application/json',
        body: JSON.stringify({
          id: 'user-e2e',
          email: 'e2e@example.com',
          created_at: '2026-01-01T00:00:00Z',
          memberships,
        }),
      })
      return
    }

    if (path === '/api/v1/invitations' && method === 'GET') {
      await route.fulfill({
        status: 200,
        contentType: 'application/json',
        body: JSON.stringify([]),
      })
      return
    }

    if (path === '/api/v1/tenants' && method === 'GET') {
      await route.fulfill({
        status: 200,
        contentType: 'application/json',
        body: JSON.stringify(
          memberships.map((m) => ({
            ...m,
            plan: 'free',
            status: 'active',
          })),
        ),
      })
      return
    }

    if (path === '/api/v1/tenants' && method === 'POST') {
      const body = req.postDataJSON() as { name: string; slug: string }
      const tenant = {
        id: 'tenant-owner',
        name: body.name,
        slug: body.slug,
        plan: 'free',
        status: 'active',
        created_at: '2026-01-01T00:00:00Z',
        updated_at: '2026-01-01T00:00:00Z',
      }
      memberships.push({
        tenant_id: tenant.id,
        slug: tenant.slug,
        name: tenant.name,
        role: 'owner',
      })
      docsByTenant.set(tenant.id, [])
      await route.fulfill({
        status: 201,
        contentType: 'application/json',
        body: JSON.stringify(tenant),
      })
      return
    }

    const tenantDetailMatch = path.match(/^\/api\/v1\/tenants\/([^/]+)$/)
    if (tenantDetailMatch && method === 'GET') {
      const tenantId = tenantDetailMatch[1]!
      const membership = memberships.find((m) => m.tenant_id === tenantId)
      if (!membership) {
        await route.fulfill({ status: 404, body: '' })
        return
      }
      await route.fulfill({
        status: 200,
        contentType: 'application/json',
        body: JSON.stringify({
          id: membership.tenant_id,
          name: membership.name,
          slug: membership.slug,
          plan: 'free',
          status: 'active',
          role: membership.role,
          created_at: '2026-01-01T00:00:00Z',
          updated_at: '2026-01-01T00:00:00Z',
        }),
      })
      return
    }

    if (tenantDetailMatch && method === 'PATCH') {
      const tenantId = tenantDetailMatch[1]!
      const membership = memberships.find((m) => m.tenant_id === tenantId)
      const body = req.postDataJSON() as { name?: string; slug?: string }
      if (membership) {
        if (body.name) membership.name = body.name
        if (body.slug) membership.slug = body.slug
      }
      await route.fulfill({
        status: 200,
        contentType: 'application/json',
        body: JSON.stringify({
          id: tenantId,
          name: membership?.name ?? 'Updated',
          slug: membership?.slug ?? 'updated',
          plan: 'free',
          status: 'active',
          created_at: '2026-01-01T00:00:00Z',
          updated_at: '2026-01-03T00:00:00Z',
        }),
      })
      return
    }

    const membersMatch = path.match(/^\/api\/v1\/tenants\/([^/]+)\/members$/)
    if (membersMatch && method === 'GET') {
      await route.fulfill({
        status: 200,
        contentType: 'application/json',
        body: JSON.stringify([
          {
            user_id: 'user-e2e',
            email: 'e2e@example.com',
            role: 'owner',
            status: 'active',
            joined_at: '2026-01-01T00:00:00Z',
          },
        ]),
      })
      return
    }

    const usageMatch = path.match(/^\/api\/v1\/tenants\/([^/]+)\/usage$/)
    if (usageMatch && method === 'GET') {
      await route.fulfill({
        status: 200,
        contentType: 'application/json',
        body: JSON.stringify({
          scope: 'tenant',
          from: '2026-01-01T00:00:00Z',
          to: '2026-01-31T00:00:00Z',
          total_requests: 2,
          total_input_tokens: 120,
          total_output_tokens: 30,
          total_embedding_tokens: 10,
          total_estimated_cost_usd: 0.00004,
          by_model: [
            {
              provider: 'openai',
              model: 'gpt-4o-mini',
              outcome: 'succeeded',
              requests: 2,
              input_tokens: 120,
              output_tokens: 30,
              embedding_tokens: 10,
              estimated_cost_usd: 0.00004,
            },
          ],
        }),
      })
      return
    }

    const auditMatch = path.match(/^\/api\/v1\/tenants\/([^/]+)\/audit-logs$/)
    if (auditMatch && method === 'GET') {
      await route.fulfill({
        status: 200,
        contentType: 'application/json',
        body: JSON.stringify({
          items: [
            {
              id: 'audit-e2e-1',
              tenant_id: auditMatch[1]!,
              actor_user_id: 'user-e2e',
              action: 'document.uploaded',
              resource_type: 'document',
              resource_id: 'doc-uploaded-1',
              request_id: 'req-audit-1',
              source_ip: '127.0.0.1',
              metadata: { mime_type: 'text/plain', deduplicated: false },
              created_at: '2026-01-02T00:00:00Z',
            },
          ],
          next_cursor: null,
        }),
      })
      return
    }

    const docDetailMatch = path.match(
      /^\/api\/v1\/tenants\/([^/]+)\/documents\/([^/]+)$/,
    )
    if (docDetailMatch && method === 'GET') {
      const [, tenantId, docId] = docDetailMatch
      const docs = docsByTenant.get(tenantId!) ?? []
      const doc = docs.find((d) => d.id === docId)
      if (!doc) {
        await route.fulfill({ status: 404, body: '' })
        return
      }
      await route.fulfill({
        status: 200,
        contentType: 'application/json',
        body: JSON.stringify(doc),
      })
      return
    }

    const docsMatch = path.match(/^\/api\/v1\/tenants\/([^/]+)\/documents$/)
    if (docsMatch && method === 'GET') {
      const tenantId = docsMatch[1]!
      const statusFilter = url.searchParams.get('status')
      const all = docsByTenant.get(tenantId) ?? []
      const filtered = statusFilter
        ? all.filter((d) => d.status === statusFilter)
        : all
      await route.fulfill({
        status: 200,
        contentType: 'application/json',
        body: JSON.stringify(filtered),
      })
      return
    }

    if (docsMatch && method === 'POST') {
      const tenantId = docsMatch[1]!
      const existing = docsByTenant.get(tenantId) ?? []
      const already = existing.find((d) => d.original_filename === 'notes.txt')
      if (already) {
        await route.fulfill({
          status: 200,
          contentType: 'application/json',
          body: JSON.stringify(already),
        })
        return
      }
      const created: MockDoc = {
        id: 'doc-uploaded-1',
        title: 'Engineering Notes',
        original_filename: 'notes.txt',
        content_hash: 'hash-notes',
        mime_type: 'text/plain',
        size_bytes: 128,
        status: 'pending',
        chunk_count: 0,
        uploaded_by: 'user-e2e',
        failure_code: null,
        created_at: '2026-01-02T00:00:00Z',
        updated_at: '2026-01-02T00:00:00Z',
      }
      existing.unshift(created)
      docsByTenant.set(tenantId, existing)
      await route.fulfill({
        status: 202,
        contentType: 'application/json',
        body: JSON.stringify(created),
      })
      return
    }

    const statusMatch = path.match(
      /^\/api\/v1\/tenants\/([^/]+)\/documents\/([^/]+)\/status$/,
    )
    if (statusMatch && method === 'GET') {
      const [, tenantId, docId] = statusMatch
      const docs = docsByTenant.get(tenantId!) ?? []
      const doc = docs.find((d) => d.id === docId)
      if (doc) {
        doc.status = 'ready'
        doc.chunk_count = 3
        doc.updated_at = '2026-01-02T00:00:05Z'
      }
      await route.fulfill({
        status: 200,
        contentType: 'application/json',
        body: JSON.stringify({
          id: docId,
          status: 'ready',
          chunk_count: 3,
          failure_code: null,
          updated_at: '2026-01-02T00:00:05Z',
        }),
      })
      return
    }

    const searchMatch = path.match(/^\/api\/v1\/tenants\/([^/]+)\/search$/)
    if (searchMatch && method === 'POST') {
      await route.fulfill({
        status: 200,
        contentType: 'application/json',
        body: JSON.stringify({
          mode: 'hybrid',
          results: [
            {
              document_id: 'doc-uploaded-1',
              chunk_index: 0,
              chunk_id: 'chunk-e2e-1',
              document_title: 'Engineering Notes',
              snippet: 'Hybrid search fuses vector and lexical ranks via RRF.',
              page_start: 1,
              page_end: 1,
              heading: 'Retrieval',
              score: 0.032,
              vector_rank: 1,
              lexical_rank: 1,
            },
          ],
        }),
      })
      return
    }

    const convListMatch = path.match(/^\/api\/v1\/tenants\/([^/]+)\/conversations$/)
    if (convListMatch && method === 'GET') {
      const tenantId = convListMatch[1]!
      await route.fulfill({
        status: 200,
        contentType: 'application/json',
        body: JSON.stringify({
          items: convsByTenant.get(tenantId) ?? [],
          next_cursor: null,
        }),
      })
      return
    }
    if (convListMatch && method === 'POST') {
      const tenantId = convListMatch[1]!
      const body = (req.postDataJSON() ?? {}) as { title?: string }
      const list = convsByTenant.get(tenantId) ?? []
      const id = `conv-e2e-${list.length + 1}`
      const now = new Date().toISOString()
      const created = {
        id,
        title: body.title ?? 'New chat',
        has_summary: false,
        summary_up_to_seq: 0,
        next_seq: 0,
        created_at: now,
        updated_at: now,
      }
      list.unshift(created)
      convsByTenant.set(tenantId, list)
      msgsByConv.set(id, [])
      await route.fulfill({
        status: 201,
        contentType: 'application/json',
        body: JSON.stringify(created),
      })
      return
    }

    const convDetailMatch = path.match(
      /^\/api\/v1\/tenants\/([^/]+)\/conversations\/([^/]+)$/,
    )
    if (convDetailMatch && method === 'GET') {
      const [, tenantId, convId] = convDetailMatch
      const list = convsByTenant.get(tenantId!) ?? []
      const conv = list.find((c) => c.id === convId)
      if (!conv) {
        await route.fulfill({ status: 404, body: '' })
        return
      }
      await route.fulfill({
        status: 200,
        contentType: 'application/json',
        body: JSON.stringify({
          conversation: conv,
          messages: msgsByConv.get(conv.id) ?? [],
        }),
      })
      return
    }
    if (convDetailMatch && method === 'PATCH') {
      const [, tenantId, convId] = convDetailMatch
      const list = convsByTenant.get(tenantId!) ?? []
      const conv = list.find((c) => c.id === convId)
      if (!conv) {
        await route.fulfill({ status: 404, body: '' })
        return
      }
      const body = req.postDataJSON() as { title: string }
      conv.title = body.title
      await route.fulfill({
        status: 200,
        contentType: 'application/json',
        body: JSON.stringify(conv),
      })
      return
    }
    if (convDetailMatch && method === 'DELETE') {
      const [, tenantId, convId] = convDetailMatch
      const list = convsByTenant.get(tenantId!) ?? []
      convsByTenant.set(
        tenantId!,
        list.filter((c) => c.id !== convId),
      )
      msgsByConv.delete(convId!)
      await route.fulfill({ status: 204, body: '' })
      return
    }

    const ragMatch = path.match(/^\/api\/v1\/tenants\/([^/]+)\/rag\/ask\/stream$/)
    if (ragMatch && method === 'POST') {
      askCount += 1
      const reqBody = (req.postDataJSON() ?? {}) as {
        question?: string
        conversation_id?: string
      }
      const source = {
        index: 1,
        source_id: 'S1',
        document_id: 'doc-uploaded-1',
        chunk_index: 0,
        chunk_id: 'chunk-e2e-1',
        title: 'Engineering Notes',
        page_start: 1,
        page_end: 1,
        heading: 'Retrieval',
        heading_path: ['Search', 'Retrieval'],
        embedding_version: 'v1',
      }
      if (askCount <= 2) {
        const answerText =
          askCount === 1
            ? 'Hybrid search uses RRF [S1].'
            : 'Follow-up RRF detail confirmed [S1].'
        if (reqBody.conversation_id) {
          const msgs = msgsByConv.get(reqBody.conversation_id) ?? []
          const now = new Date().toISOString()
          msgs.push(
            {
              id: `msg-u-${askCount}`,
              seq: msgs.length + 1,
              role: 'user',
              content: reqBody.question ?? '',
              citations: [],
              retrieval_mode: null,
              model: null,
              finish_reason: null,
              usage: null,
              created_at: now,
            },
            {
              id: `msg-a-${askCount}`,
              seq: msgs.length + 2,
              role: 'assistant',
              content: answerText,
              citations: [source],
              retrieval_mode: 'hybrid',
              model: 'fake-llm',
              finish_reason: 'stop',
              usage: {
                input_tokens: 40,
                output_tokens: 12,
                embedding_tokens: 5,
                estimated_cost_usd: 0.00001,
              },
              created_at: now,
            },
          )
          msgsByConv.set(reqBody.conversation_id, msgs)
        }
        const body =
          `event: message_start\ndata: ${JSON.stringify({
            request_id: `req-e2e-rag-${askCount}`,
            conversation_id: reqBody.conversation_id,
            model: 'fake-llm',
            prompt_version: 'rag-v5',
            retrieval_mode: 'hybrid',
            sources: [source],
          })}\n\n` +
          `event: token\ndata: ${JSON.stringify({ text: answerText })}\n\n` +
          `event: citation\ndata: ${JSON.stringify(source)}\n\n` +
          `event: usage\ndata: ${JSON.stringify({
            input_tokens: 40,
            output_tokens: 12,
            embedding_tokens: 5,
            estimated_cost_usd: 0.00001,
          })}\n\n` +
          `event: message_end\ndata: ${JSON.stringify({ finish_reason: 'stop' })}\n\n`

        await route.fulfill({
          status: 200,
          contentType: 'text/event-stream',
          body,
        })
        return
      }
      // Third Ask call stays open briefly so Cancel / Stop generating can be exercised
      await new Promise((resolve) => setTimeout(resolve, 4000))
      await route.abort()
      return
    }

    await route.fulfill({ status: 404, body: '' })
  })
}

test('full core journey: auth, reload hygiene, upload/poll/duplicate, search, ask citations & cancel, viewer isolation, and axe checks', async ({
  page,
}) => {
  if (!LIVE_API) {
    await installMockBackend(page)
  }

  // 1. Login view keyboard + full axe check (including color-contrast)
  await page.goto('/login')
  await expect(page.getByRole('heading', { name: 'Sign in' })).toBeVisible()
  await assertNoSeriousA11yViolations(page)
  await page.keyboard.press('Tab')
  await expect(
    page.getByRole('link', { name: 'Portfolio Engine' }),
  ).toBeFocused()

  // Register -> auto-login -> /tenants -> create workspace
  await page.getByRole('link', { name: 'Create one' }).click()
  await expect(
    page.getByRole('heading', { name: 'Create account' }),
  ).toBeVisible()
  const uniqueEmail = LIVE_API
    ? `e2e-${Date.now()}@example.com`
    : 'e2e@example.com'
  await page.getByLabel('Email').fill(uniqueEmail)
  await page.getByLabel('Password').fill('strongpassword123')
  await page.getByRole('button', { name: 'Create account' }).click()

  // Wait for authenticated shell, then ensure we are on /tenants for axe + workspace creation
  await expect(page.getByRole('link', { name: 'Workspaces' })).toBeVisible()
    if (!LIVE_API) {
      // Mock backend pre-seeds 1 membership (tenant-viewer), so TenantPickerPage auto-selects it
      // before we navigate back to /tenants via Workspaces.
      await expect(page).toHaveURL(/\/t\/tenant-viewer\/documents$/)
      await page.getByRole('link', { name: 'Workspaces' }).click()
    } else if (!page.url().endsWith('/tenants')) {
      await page.getByRole('link', { name: 'Workspaces' }).click()
    }
    await expect(
      page.getByRole('heading', { name: 'Choose a workspace' }),
    ).toBeVisible()
    await assertNoSeriousA11yViolations(page)

    const slug = LIVE_API ? `acme-${Date.now().toString().slice(-6)}` : 'acme-eng'
    await page.getByLabel('Workspace name').fill('Acme Engineering')
    await page.getByLabel('Slug').fill(slug)
    await page.getByRole('button', { name: 'Create workspace' }).click()

    await expect(
      page.getByRole('heading', { name: 'Documents', exact: true }),
    ).toBeVisible()

    // Reload page -> verify cookie refresh restores session and storage holds zero tokens
    await page.reload()
    await expect(
      page.getByRole('heading', { name: 'Documents', exact: true }),
    ).toBeVisible()
    await assertNoTokensInWebStorage(page)
    await assertNoSeriousA11yViolations(page)

    // 2. Upload document -> wait for ready -> re-upload duplicate notice
    await page.getByLabel(/Title override/i).fill('Engineering Notes')
    const fileBuffer = Buffer.from(
      'Hybrid search fuses vector and lexical ranks via RRF.\n',
      'utf-8',
    )
    await page.locator('#document-file').setInputFiles({
      name: 'notes.txt',
      mimeType: 'text/plain',
      buffer: fileBuffer,
    })
    await expect(page.getByText('Uploaded and queued for indexing')).toBeVisible()
    await expect(page.getByText('Engineering Notes')).toBeVisible()
    await expect(page.getByText('ready', { exact: true })).toBeVisible({
      timeout: 10_000,
    })

    // Re-upload same file -> duplicate 200 notice
    await page.locator('#document-file').setInputFiles({
      name: 'notes.txt',
      mimeType: 'text/plain',
      buffer: fileBuffer,
    })
    await expect(page.getByText(/This file was already uploaded as/i)).toBeVisible()

    // 3. Navigate to Search via AppShell -> verify snippet + highlight link + axe
    await page.getByRole('link', { name: 'Search' }).click()
    await expect(
      page.getByRole('heading', { name: 'Hybrid search' }),
    ).toBeVisible()
    await assertNoSeriousA11yViolations(page)

    await page.getByLabel('Search query').fill('RRF hybrid search')
    await page.getByRole('button', { name: 'Search' }).click()
    await expect(
      page.getByText(/Hybrid search fuses vector and lexical ranks/i),
    ).toBeVisible()
    await expect(
      page.getByRole('link', { name: 'Engineering Notes' }),
    ).toHaveAttribute('href', /\/documents\?highlight=/)

    // 4. Navigate to Ask via AppShell -> verify multi-turn streaming + [S1] citation + reload persistence + axe
    await page.getByRole('link', { name: 'Ask' }).click()
    await expect(
      page.getByRole('heading', { name: 'Ask', exact: true }),
    ).toBeVisible()
    await assertNoSeriousA11yViolations(page)

    await page.getByLabel('Question').fill('How does hybrid search fuse ranks?')
    await page.getByRole('button', { name: 'Ask' }).click()
    await expect(page.getByText('Hybrid search uses RRF')).toBeVisible()
    await expect(page.getByRole('button', { name: '[S1]' })).toBeVisible()
    await page.getByText('Sources (1)').click()
    await expect(page.getByText('Search › Retrieval')).toBeVisible()
    await expect(page).toHaveURL(/\?c=/)
    await assertNoSeriousA11yViolations(page)

    // Follow-up turn in the same conversation
    await page.getByLabel('Question').fill('Tell me more about RRF?')
    await page.getByRole('button', { name: 'Ask' }).click()
    await expect(page.getByText('Follow-up RRF detail confirmed')).toBeVisible()

    // Reload preserves ?c=<id> conversation thread
    if (!LIVE_API) {
      await page.reload()
      await expect(page.getByText('Hybrid search uses RRF')).toBeVisible()
      await expect(page.getByText('Follow-up RRF detail confirmed')).toBeVisible()
    }

    // Test Stop generating cancellation in mocked mode + sidebar delete
    if (!LIVE_API) {
      await page.getByRole('button', { name: '+ New chat' }).click()
      await page.getByLabel('Question').fill('Cancel this stream')
      await page.getByRole('button', { name: 'Ask' }).click()
      await page.getByRole('button', { name: 'Stop generating' }).click()
      await expect(page.getByText('Generation stopped.')).toBeVisible()

      await page.getByRole('button', { name: 'Delete Cancel this stream' }).click()
      await page.getByRole('button', { name: 'Delete', exact: true }).click()
      await expect(page.getByRole('button', { name: 'Delete Cancel this stream' })).toHaveCount(0)
    }

    // 5. Visit Document Detail, Usage, Members, Audit Logs, Settings + axe checks
    await page.getByRole('link', { name: 'Documents' }).click()
    await page.getByRole('link', { name: 'Engineering Notes' }).click()
    await expect(
      page.getByRole('heading', { name: 'Engineering Notes' }),
    ).toBeVisible()
    await assertNoSeriousA11yViolations(page)

    await page.getByRole('link', { name: 'Usage' }).click()
    await expect(
      page.getByRole('heading', { name: 'AI Usage' }),
    ).toBeVisible()
    await assertNoSeriousA11yViolations(page)

    await page.getByRole('link', { name: 'Members' }).click()
    await expect(
      page.getByRole('heading', { name: 'Members', exact: true }),
    ).toBeVisible()
    await assertNoSeriousA11yViolations(page)

    await page.getByRole('link', { name: 'Audit Logs' }).click()
    await expect(
      page.getByRole('heading', { name: 'Audit logs' }),
    ).toBeVisible()
    await assertNoSeriousA11yViolations(page)

    await page.getByRole('link', { name: 'Settings' }).click()
    await expect(
      page.getByRole('heading', { name: 'Workspace settings' }),
    ).toBeVisible()
    await assertNoSeriousA11yViolations(page)

    // 6. Role & tenant isolation + Sign out
    if (!LIVE_API) {
      await page.getByLabel('Switch workspace').selectOption('tenant-viewer')
      await expect(page.getByText('Viewer Reference Manual')).toBeVisible()
      await expect(page.getByText('Engineering Notes')).toHaveCount(0)
      await expect(page.getByText('Upload document')).toHaveCount(0)
      await expect(page.getByRole('button', { name: 'Delete' })).toHaveCount(0)
      await expect(page.getByRole('link', { name: 'Usage' })).toHaveCount(0)
      await expect(page.getByRole('link', { name: 'Members' })).toHaveCount(0)
      await expect(page.getByRole('link', { name: 'Audit Logs' })).toHaveCount(0)
    }

    await page.getByRole('button', { name: 'Sign out' }).click()
    await expect(page.getByRole('heading', { name: 'Sign in' })).toBeVisible()
    await assertNoTokensInWebStorage(page)
  })
