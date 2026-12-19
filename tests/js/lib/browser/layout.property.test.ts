import * as fc from 'fast-check';
import { describe, expect, it } from 'vite-plus/test';
import { layoutMode } from '@/lib/browser/layout';

describe('layout properties', () => {
    // Feature: laranas-drive-parity, Property 75: Layout mode is determined by container width
    // **Validates: Requirements 19.1, 19.3**
    it('is narrow if and only if width is below 640', () => {
        return fc.assert(
            fc.property(
                fc.oneof(
                    fc.integer({ min: 0, max: 4000 }),
                    fc.integer({ min: 635, max: 645 }),
                    fc.double({ min: 0, max: 4000, noNaN: true }),
                ),
                (width) => {
                    expect(layoutMode(width) === 'narrow').toBe(width < 640);
                },
            ),
            { numRuns: 200 },
        );
    });
});
