import type { ApiError, ErrorCode } from '../bindings';

const CODES: ReadonlySet<ErrorCode> = new Set<ErrorCode>([
  'invalid_input',
  'not_found',
  'path_not_allowed',
  'cancelled',
  'target_app_running',
  'verification_failed',
  'busy',
  'conflict',
  'internal',
]);

/** Narrows anything a command rejected with into our `ApiError` contract. */
export function toApiError(e: unknown): ApiError {
  if (typeof e === 'object' && e !== null && 'code' in e && 'message' in e) {
    const code = (e as { code: unknown }).code;
    if (typeof code === 'string' && CODES.has(code as ErrorCode)) {
      return e as ApiError;
    }
  }
  return { code: 'internal', message: String(e) };
}
