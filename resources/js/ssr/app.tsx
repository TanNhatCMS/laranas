import { createCache, extractStyle, StyleProvider } from '@ant-design/cssinjs';
import { createInertiaApp } from '@inertiajs/react';
import createServer from '@inertiajs/react/server';
import type { ComponentType } from 'react';
import { renderToString } from 'react-dom/server';
import PersistentLayout from '../components/PersistentLayout';

/**
 * antd writes its CSS at render time. Each request gets its own cache, and the collected `<style>` tags go into
 * the head, so the server HTML is styled before the client bundle loads. They carry the request's CSP nonce
 * (shared as `csp_nonce`), or `style-src` would block them.
 */
function antdStyles(cache: ReturnType<typeof createCache>, nonce: unknown): string {
    const styles = extractStyle(cache);
    if (typeof nonce !== 'string' || nonce === '') return styles;
    const attribute = nonce.replace(/[&"<>]/g, '');
    return styles.replace(/<style\b/g, `<style nonce="${attribute}"`);
}

// Explicit, because the plugin's default page lookup is relative to this file's folder.
const pages = import.meta.glob<{ default: ComponentType }>('../pages/**/*.tsx');

type RenderPage = (
    page: Parameters<Parameters<typeof createServer>[0]>[0],
    render: typeof renderToString,
) => Promise<{ head: string[]; body: string }>;

createServer(async (page) => {
    const cache = createCache();
    const render = (await createInertiaApp({
        resolve: async (name) => {
            const load = pages[`../pages/${name}.tsx`];
            if (!load) throw new Error(`Page not found: ${name}`);
            return (await load()).default;
        },
        layout: () => PersistentLayout,
        serverHead: true,
        withApp: (app) => <StyleProvider cache={cache}>{app}</StyleProvider>,
    })) as unknown as RenderPage | undefined;
    if (!render) throw new Error('createInertiaApp returned no SSR render function');
    const { head, body } = await render(page, renderToString);
    return { head: [...head, antdStyles(cache, page.props.csp_nonce)], body };
});
