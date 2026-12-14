/**
 * Pinned Swagger UI assets with Subresource Integrity, shared by `/docs` and mirrored in
 * `crates/api/src/openapi.rs` (`/api/swagger-ui`); a unit test keeps the two in sync.
 */
export const SWAGGER_UI = {
  css: 'https://cdn.jsdelivr.net/npm/swagger-ui-dist@5.36.0/swagger-ui.css',
  cssIntegrity: 'sha384-z/AtSaOHGn5MJ5auAHXUypohywlIWLBZo1jeGmhdpVIbCnFhxAH92cwdV41oyINc',
  js: 'https://cdn.jsdelivr.net/npm/swagger-ui-dist@5.36.0/swagger-ui-bundle.js',
  jsIntegrity: 'sha384-fUpRgC19yPykTqzdrUbdAg8NTiu16NEKf9U12J+IJWCg8/1mEI8f2+PEIz60Wyd+',
} as const
