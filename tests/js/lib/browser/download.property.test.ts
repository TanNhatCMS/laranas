import { describe, it } from 'vite-plus/test';
import * as fc from 'fast-check';
import { canDownload } from '@/lib/browser/actions';

// Feature: laranas-drive-parity, Property 73: Download control follows rights and link flags
// **Validates: Requirements 10.12**
describe('download control', () => {
    it('is offered iff the user has the right and no block-download flag applies', () => {
        return fc.assert(
            fc.property(fc.boolean(), fc.option(fc.boolean(), { nil: undefined }), (right, block) => {
                const offered = canDownload({ canDownload: right, blockDownload: block });
                return offered === (right && block !== true);
            }),
            { numRuns: 200 },
        );
    });
});
