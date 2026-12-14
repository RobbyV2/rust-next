'use client'

import Link from 'next/link'
import Script from 'next/script'
import spec from '@/crates/api/openapi.json'
import { resolveApiOrigin } from '../lib/api'
import { SWAGGER_UI } from '../lib/swaggerUi'

declare global {
  interface Window {
    SwaggerUIBundle?: (options: Record<string, unknown>) => unknown
  }
}

/**
 * API reference rendered from the committed OpenAPI contract, so it works in every mode,
 * including the static export (GitHub Pages) where no Rust server is running.
 */
export default function DocsPage() {
  const mount = () => {
    const origin = resolveApiOrigin(process.env.NEXT_PUBLIC_API_URL, true) || window.location.origin
    window.SwaggerUIBundle?.({
      spec: { ...spec, servers: [{ url: origin }] },
      dom_id: '#swagger-ui',
      deepLinking: true,
    })
  }

  return (
    <main className="min-h-screen bg-white">
      <link
        rel="stylesheet"
        href={SWAGGER_UI.css}
        integrity={SWAGGER_UI.cssIntegrity}
        crossOrigin="anonymous"
        precedence="default"
      />
      <div className="px-8 pt-6">
        <Link href="/" className="text-blue-600 hover:underline text-sm">
          &larr; Home
        </Link>
      </div>
      <div id="swagger-ui" />
      <Script
        src={SWAGGER_UI.js}
        integrity={SWAGGER_UI.jsIntegrity}
        crossOrigin="anonymous"
        strategy="afterInteractive"
        onReady={mount}
      />
    </main>
  )
}
