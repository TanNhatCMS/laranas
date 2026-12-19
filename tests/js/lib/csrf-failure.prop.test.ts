import * as fc from 'fast-check';
import { describe, expect, test } from 'vite-plus/test';
import { CSRF_ERROR_HEADER, CSRF_MISMATCH_VALUE, isCsrfFailure } from '@/lib/api';

// Feature: rust-framework-upgrade, Property 7: Frontend classifies CSRF failures by header only
// **Validates: Requirements 8.1, 8.2, 8.3**

// Response forbids a body on 1xx/204/205/304, so those statuses are excluded from generation.
const statusArb = fc.integer({ min: 200, max: 599 }).filter((s) => ![204, 205, 304].includes(s));
const bodyArb = fc.oneof(
    fc.constant(null),
    fc.string(),
    fc.constant('{"message":"Unauthorized"}'),
    fc.constant('{"message":"CSRF token mismatch."}'),
    fc.constant('token-mismatch'),
);
const otherHeaderValueArb = fc.option(
    fc.string().filter((v) => v !== CSRF_MISMATCH_VALUE && v.trim() === v && !/[\r\n\0]/.test(v)),
    { nil: undefined },
);

function build(status: number, body: string | null, header: string | undefined): Response {
    const headers = new Headers();
    if (header !== undefined) headers.set(CSRF_ERROR_HEADER, header);
    return new Response(body, { status, headers });
}

describe('isCsrfFailure (Property 7)', () => {
    test('403 with the token-mismatch header is a CSRF failure regardless of body', () => {
        return fc.assert(
            fc.property(bodyArb, (body) => {
                expect(isCsrfFailure(build(403, body, CSRF_MISMATCH_VALUE))).toBe(true);
            }),
            { numRuns: 100 },
        );
    });

    test('403 without the header or with another value is not a CSRF failure', () => {
        return fc.assert(
            fc.property(bodyArb, otherHeaderValueArb, (body, header) => {
                expect(isCsrfFailure(build(403, body, header))).toBe(false);
            }),
            { numRuns: 100 },
        );
    });

    test('non-403 statuses (including 419) never count, even with the header', () => {
        return fc.assert(
            fc.property(
                statusArb.filter((s) => s !== 403),
                bodyArb,
                fc.option(fc.constant(CSRF_MISMATCH_VALUE), { nil: undefined }),
                (status, body, header) => {
                    expect(isCsrfFailure(build(status, body, header))).toBe(false);
                },
            ),
            { numRuns: 100 },
        );
    });

    test('419 with the header is not a CSRF failure', () => {
        expect(isCsrfFailure(build(419, null, CSRF_MISMATCH_VALUE))).toBe(false);
    });
});
