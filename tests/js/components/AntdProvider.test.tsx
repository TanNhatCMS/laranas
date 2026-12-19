// @vitest-environment jsdom
import { afterEach, describe, expect, it } from 'vite-plus/test';
import { cspNonce } from '@/components/AntdProvider';

afterEach(() => {
    document.head.innerHTML = '';
});

describe('cspNonce', () => {
    it('reads the nonce from the Vite-style csp-nonce meta tag', () => {
        document.head.innerHTML = '<meta property="csp-nonce" nonce="abc123">';
        expect(cspNonce()).toBe('abc123');
    });

    it('is undefined without the tag or with an empty nonce (CSP off)', () => {
        expect(cspNonce()).toBeUndefined();
        document.head.innerHTML = '<meta property="csp-nonce" nonce="">';
        expect(cspNonce()).toBeUndefined();
    });
});
