import createClient from 'openapi-fetch'
import createReactQueryClient from 'openapi-react-query'
import type { components, paths } from './api.gen'

export type { components, operations, paths } from './api.gen'
export type Schemas = components['schemas']
export type HealthResponse = Schemas['HealthResponse']
export type ReadyResponse = Schemas['ReadyResponse']
export type HelloResponse = Schemas['HelloResponse']
export type GreetResponse = Schemas['GreetResponse']
export type SearchResponse = Schemas['SearchResponse']
export type CreatePayload = Schemas['CreatePayload']
export type CreateResponse = Schemas['CreateResponse']
export type EnvResponse = Schemas['EnvResponse']
export type ErrorResponse = Schemas['ErrorResponse']

/**
 * Resolves the origin used by `openapi-fetch` (whose paths already include `/api/...`).
 */
export function resolveApiOrigin(
  url: string | undefined,
  hasWindow: boolean,
  host?: string,
  port?: string
): string {
  if (url) return url.replace(/\/+$/, '')
  if (hasWindow) return ''
  return `http://${host || '127.0.0.1'}:${port || '3000'}`
}

/**
 * Full `/api` base URL helper (useful for manual fetch calls).
 */
export function resolveApiBase(
  url: string | undefined,
  hasWindow: boolean,
  host?: string,
  port?: string
): string {
  const origin = resolveApiOrigin(url, hasWindow, host, port)
  return `${origin}/api`
}

export const api = createClient<paths>({
  baseUrl: resolveApiOrigin(
    process.env.NEXT_PUBLIC_API_URL,
    typeof window !== 'undefined',
    process.env.HOST,
    process.env.SERVER_PORT
  ),
})

/**
 * Type-safe TanStack Query hooks backed by the OpenAPI schema:
 * `$api.useQuery('get', '/api/hello')`, `$api.useMutation('post', '/api/create')`, etc.
 */
export const $api = createReactQueryClient(api)

export class ApiError extends Error {
  constructor(
    message: string,
    public status: number,
    public data?: unknown
  ) {
    super(message)
    this.name = 'ApiError'
  }
}

function isErrorResponse(value: unknown): value is ErrorResponse {
  return (
    typeof value === 'object' &&
    value !== null &&
    'error' in value &&
    typeof (value as { error: unknown }).error === 'string'
  )
}

function unwrap<T>(result: { data?: T; error?: unknown; response: Response }): T {
  if (result.error !== undefined || !result.response.ok || result.data === undefined) {
    const message = isErrorResponse(result.error) ? result.error.error : result.response.statusText
    throw new ApiError(message, result.response.status, result.error)
  }
  return result.data
}

export async function hello(): Promise<HelloResponse> {
  return unwrap(await api.GET('/api/hello'))
}

export async function greet(name: string): Promise<GreetResponse> {
  return unwrap(await api.GET('/api/greet/{name}', { params: { path: { name } } }))
}

export async function search(query: string): Promise<SearchResponse> {
  return unwrap(await api.GET('/api/search', { params: { query: { q: query } } }))
}

export async function createItem(payload: CreatePayload): Promise<CreateResponse> {
  return unwrap(await api.POST('/api/create', { body: payload }))
}
