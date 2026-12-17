// @vitest-environment jsdom
import { act, cleanup, render, screen } from '@testing-library/react';
import { useState } from 'react';
import { afterEach, describe, expect, it, vi } from 'vite-plus/test';
import { configureUploadQueue } from '@/lib/browser/uploadQueue';
import PersistentLayout from '@/components/PersistentLayout';
import { flush, gatedTransport } from './uploadTestTransport';

afterEach(() => {
    cleanup();
    vi.restoreAllMocks();
});

/** Stands in for Inertia swapping the page component inside the persistent layout. */
function App() {
    const [page, setPage] = useState('A');
    return (
        <PersistentLayout>
            <button type="button" onClick={() => setPage(page === 'A' ? 'B' : 'A')}>
                visit
            </button>
            <h1>Page {page}</h1>
        </PersistentLayout>
    );
}

const guardCalls = (spy: ReturnType<typeof vi.spyOn>, type: string) =>
    spy.mock.calls.filter((c: unknown[]) => c[0] === type).length;

describe('TransferWidget persistence (Requirements 11.14, 11.16)', () => {
    it('keeps the transfer and its state across a page visit', async () => {
        const gate = gatedTransport();
        const queue = configureUploadQueue({ transport: gate.transport });
        render(<App />);
        await act(async () => {
            queue.enqueue({ fileName: 'big.bin', size: 5, folderId: 1, folderName: 'Docs' });
            await flush();
        });
        expect(screen.getByText('Page A')).toBeTruthy();
        expect(screen.getByText('big.bin')).toBeTruthy();

        await act(async () => {
            screen.getByRole('button', { name: 'visit' }).click();
            await flush();
        });
        expect(screen.getByText('Page B')).toBeTruthy();
        expect(screen.getByText('big.bin')).toBeTruthy();
        expect(screen.getByTestId('transfer-status').textContent).toBe('Uploading');

        await act(async () => {
            gate.release();
            await flush();
        });
        expect(screen.getByTestId('transfer-status').textContent).toBe('Completed');
    });

    it('registers beforeunload only while a transfer is uploading', async () => {
        const add = vi.spyOn(window, 'addEventListener');
        const remove = vi.spyOn(window, 'removeEventListener');
        const gate = gatedTransport();
        const queue = configureUploadQueue({ transport: gate.transport });
        render(<App />);
        expect(guardCalls(add, 'beforeunload')).toBe(0);

        await act(async () => {
            queue.enqueue({ fileName: 'a.bin', size: 5, folderId: 1 });
            await flush();
        });
        expect(guardCalls(add, 'beforeunload')).toBe(1);
        expect(guardCalls(remove, 'beforeunload')).toBe(0);

        const event = new Event('beforeunload', { cancelable: true });
        window.dispatchEvent(event);
        expect(event.defaultPrevented).toBe(true);

        await act(async () => {
            gate.release();
            await flush();
        });
        expect(guardCalls(remove, 'beforeunload')).toBe(1);
        const after = new Event('beforeunload', { cancelable: true });
        window.dispatchEvent(after);
        expect(after.defaultPrevented).toBe(false);
    });

    it('does not register the guard for a transfer that is only queued', async () => {
        const add = vi.spyOn(window, 'addEventListener');
        const gate = gatedTransport();
        const queue = configureUploadQueue({ transport: gate.transport, maxConcurrent: 1 });
        render(<App />);
        await act(async () => {
            queue.enqueue({ fileName: 'a.bin', size: 5, folderId: 1 });
            queue.enqueue({ fileName: 'b.bin', size: 5, folderId: 1 });
            await flush();
        });
        // One guard for the single uploading transfer, none added for the queued one.
        expect(guardCalls(add, 'beforeunload')).toBe(1);
    });
});
