import { readFileSync } from 'node:fs'
import { describe, expect, test } from 'bun:test'
import { SWAGGER_UI } from '../swaggerUi'

describe('Swagger UI asset pins', () => {
  test('match the Rust-served /api/swagger-ui page', () => {
    const rust = readFileSync(
      new URL('../../../crates/api/src/openapi.rs', import.meta.url),
      'utf8'
    )
    for (const value of Object.values(SWAGGER_UI)) {
      expect(rust.includes(value)).toBe(true)
    }
  })
})
