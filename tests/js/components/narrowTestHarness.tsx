// Test-only harness for the Narrow_Layout tests (task 22.2): a ResizeObserver double that reports a chosen width.
import { act, render, screen } from '@testing-library/react';
import { vi } from 'vite-plus/test';
import BrowserShell from '@/components/BrowserShell';
import { browserItemsFor, makeFile, makeFolder } from './shellTestFixtures';
import type { Item } from '@/types/models';

type Callback = (entries: { contentRect: { width: number } }[]) => void;
const observers = new Set<Callback>();

export class MockResizeObserver {
    private readonly callback: Callback;
    constructor(callback: Callback) {
        this.callback = callback;
    }
    observe() {
        observers.add(this.callback);
    }
    unobserve() {
        observers.delete(this.callback);
    }
    disconnect() {
        observers.delete(this.callback);
    }
}

export function installResizeObserver() {
    vi.stubGlobal('ResizeObserver', MockResizeObserver);
}

export function resetResizeObserver() {
    observers.clear();
    vi.unstubAllGlobals();
}

/** Reports a shell width to every observer, as the browser would after layout. */
export function setShellWidth(width: number) {
    // Snapshot first: re-renders inside a callback can add or remove observers mid-loop.
    const snapshot = [...observers];
    act(() => {
        for (const cb of snapshot) cb([{ contentRect: { width } }]);
    });
}

export const items: Item[] = [makeFolder(10, 'Docs'), makeFile(1, 'a.txt'), makeFile(2, 'b.txt')];

export function renderShell(width: number, extra: Partial<React.ComponentProps<typeof BrowserShell>> = {}) {
    const onAction = vi.fn();
    const onOpenFolder = vi.fn();
    const onViewFile = vi.fn();
    const onNewFolder = vi.fn();
    render(
        <BrowserShell
            items={items}
            browserItems={browserItemsFor(items)}
            listProps={{ onOpenFolder, onViewFile }}
            onAction={onAction}
            onNewFolder={onNewFolder}
            {...extra}
        />,
    );
    setShellWidth(width);
    return { onAction, onOpenFolder, onViewFile, onNewFolder };
}

export const layoutOf = () => screen.getByTestId('browser-shell').getAttribute('data-layout');
