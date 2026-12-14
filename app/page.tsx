'use client'

import { useQuery } from '@connectrpc/connect-query'
import Link from 'next/link'
import { $api } from './lib/api'
import { GreetService } from './lib/rpc'

export default function Home() {
  const { data, isFetching, isError, error, refetch } = $api.useQuery(
    'get',
    '/api/hello',
    {},
    { enabled: false }
  )
  const rpc = useQuery(GreetService.method.greet, { name: 'Next.js' }, { enabled: false })

  return (
    <div className="min-h-screen flex items-center justify-center bg-gradient-to-br from-blue-50 to-indigo-100">
      <div className="bg-white rounded-lg shadow-xl p-8 max-w-md w-full">
        <h1 className="text-3xl font-bold text-gray-800 mb-6 text-center">Rust + Next.js</h1>

        <p className="text-gray-600 mb-8 text-center">
          Full-stack template with Rust backend and Next.js frontend
        </p>

        <button
          onClick={() => refetch()}
          disabled={isFetching}
          className="w-full bg-blue-600 hover:bg-blue-700 text-white font-semibold py-3 px-6 rounded-lg transition-colors disabled:bg-gray-400 disabled:cursor-not-allowed"
        >
          {isFetching ? 'Loading...' : 'Call Rust API'}
        </button>

        {data && (
          <div className="mt-6 p-4 bg-green-50 border border-green-200 rounded-lg">
            <p className="text-green-800 font-medium">Response from Rust:</p>
            <p className="text-green-700 mt-2">{data.message}</p>
          </div>
        )}

        <button
          onClick={() => rpc.refetch()}
          disabled={rpc.isFetching}
          className="mt-3 w-full bg-indigo-600 hover:bg-indigo-700 text-white font-semibold py-3 px-6 rounded-lg transition-colors disabled:bg-gray-400 disabled:cursor-not-allowed"
        >
          {rpc.isFetching ? 'Loading...' : 'Call Rust RPC (protobuf)'}
        </button>

        {rpc.data && (
          <div className="mt-6 p-4 bg-green-50 border border-green-200 rounded-lg">
            <p className="text-green-800 font-medium">ConnectRPC response:</p>
            <p className="text-green-700 mt-2">{rpc.data.message}</p>
          </div>
        )}

        {rpc.isError && (
          <div className="mt-6 p-4 bg-red-50 border border-red-200 rounded-lg">
            <p className="text-red-800 font-medium">RPC error:</p>
            <p className="text-red-700 mt-2">{String(rpc.error)}</p>
          </div>
        )}

        {isError && (
          <div className="mt-6 p-4 bg-red-50 border border-red-200 rounded-lg">
            <p className="text-red-800 font-medium">Error:</p>
            <p className="text-red-700 mt-2">{String(error)}</p>
          </div>
        )}

        <div className="mt-6 flex justify-center gap-6">
          <Link href="/wasm" className="text-blue-600 hover:underline text-sm">
            WASM Demo &rarr;
          </Link>
          <Link href="/docs" className="text-blue-600 hover:underline text-sm">
            API Docs &rarr;
          </Link>
        </div>
      </div>
    </div>
  )
}
