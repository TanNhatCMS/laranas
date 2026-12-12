import { App, ConfigProvider } from 'antd';
import viVN from 'antd/locale/vi_VN';
import type { ReactNode } from 'react';

/**
 * The nonce the server put in `<meta property="csp-nonce" nonce="…">` (Vite's convention). antd injects its
 * CSS-in-JS `<style>` tags at runtime, and the CSP `style-src` only admits them with this nonce. Browsers hide
 * the `nonce` attribute from `getAttribute` once CSP applies, so the `.nonce` property is read first.
 * Empty when CSP is off.
 */
export function cspNonce(): string | undefined {
    if (typeof document === 'undefined') return undefined;
    const meta = document.querySelector<HTMLMetaElement>('meta[property="csp-nonce"]');
    return meta?.nonce || meta?.getAttribute('nonce') || undefined;
}

const nonce = cspNonce();

export default function AntdProvider({ children }: { children?: ReactNode }) {
    return (
        <ConfigProvider
            locale={viVN}
            csp={nonce ? { nonce } : undefined}
            theme={{ token: { colorPrimary: '#2563eb', borderRadius: 8, fontFamily: 'inherit' } }}
        >
            <App component={false}>{children}</App>
        </ConfigProvider>
    );
}
