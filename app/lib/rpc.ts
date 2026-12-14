import { createClient } from '@connectrpc/connect'
import { createConnectTransport } from '@connectrpc/connect-web'
import { resolveApiOrigin } from './api'
import { GreetService } from './proto/rustnext/v1/greet_pb'

export { GreetService }

/**
 * Connect transport for the Rust server's `/rpc` (same origin unless `NEXT_PUBLIC_API_URL` is set),
 * speaking binary protobuf. Services and messages are generated from `proto/` (`just src gen`).
 */
export const transport = createConnectTransport({
  baseUrl: `${resolveApiOrigin(
    process.env.NEXT_PUBLIC_API_URL,
    typeof window !== 'undefined',
    process.env.HOST,
    process.env.SERVER_PORT
  )}/rpc`,
  useBinaryFormat: true,
})

/**
 * Imperative clients: `await greetClient.greet({ name })`. In components prefer Connect Query:
 * `useQuery(GreetService.method.greet, { name })` from `@connectrpc/connect-query`.
 */
export const greetClient = createClient(GreetService, transport)
