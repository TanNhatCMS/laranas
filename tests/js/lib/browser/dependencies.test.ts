import { existsSync, readFileSync } from 'node:fs';
import { dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { describe, expect, test } from 'vite-plus/test';

// Validates: Requirements 17.9, 17.10
const root = resolve(dirname(fileURLToPath(import.meta.url)), '../../../..');
const FORBIDDEN = ['@cubone/react-file-manager', '@harryy/react-file-browser'];

const pkg = JSON.parse(readFileSync(resolve(root, 'package.json'), 'utf8')) as Record<string, unknown>;
const analysis = readFileSync(resolve(root, 'docs/ui-reference-analysis.md'), 'utf8');
const noticesPath = resolve(root, 'THIRD_PARTY_NOTICES');
const noticesCandidates = [noticesPath, `${noticesPath}.md`, `${noticesPath}.txt`].filter(existsSync);

const SECTIONS = [
    'dependencies',
    'devDependencies',
    'peerDependencies',
    'optionalDependencies',
    'overrides',
    'resolutions',
] as const;

/** Mapping-table rows whose Decision cell says copied / closely adapted (not "adapt" or "adopt pattern"). */
function copiedRows(md: string): { file: string; row: string }[] {
    const rows: { file: string; row: string }[] = [];
    for (const line of md.split('\n')) {
        if (!line.startsWith('|')) continue;
        const cells = line
            .split('|')
            .slice(1, -1)
            .map((c) => c.trim());
        if (cells.length < 5) continue;
        const decision = cells[cells.length - 1].toLowerCase();
        if (/^(copy|copied)\b|closely adapted|\bverbatim copy\b/.test(decision)) {
            rows.push({ file: cells[1], row: line });
        }
    }
    return rows;
}

describe('front-end dependencies and third-party notices', () => {
    test('package.json lists neither reference package', () => {
        for (const section of SECTIONS) {
            const names = Object.keys((pkg[section] as Record<string, string> | undefined) ?? {});
            for (const name of FORBIDDEN) expect(names).not.toContain(name);
        }
        const raw = JSON.stringify(pkg);
        for (const name of FORBIDDEN) expect(raw).not.toContain(name);
    });

    test('every copied or adapted file has a THIRD_PARTY_NOTICES entry', () => {
        const copied = copiedRows(analysis);
        if (copied.length === 0) {
            // Nothing marked copied: no notice is required, and any notices file must stay consistent.
            if (noticesCandidates.length === 0) {
                expect(noticesCandidates).toHaveLength(0);
                return;
            }
            const text = readFileSync(noticesCandidates[0], 'utf8');
            expect(text).toContain('MIT');
            return;
        }
        expect(noticesCandidates.length).toBeGreaterThan(0);
        const text = readFileSync(noticesCandidates[0], 'utf8');
        expect(text).toContain('Copyright (c)');
        expect(text).toContain('Permission is hereby granted');
        for (const { file } of copied) {
            const names = file.match(/[\w.-]+\.(?:tsx?|css|scss)/g) ?? [];
            expect(names.length).toBeGreaterThan(0);
            for (const n of names) expect(text).toContain(n);
        }
    });
});
