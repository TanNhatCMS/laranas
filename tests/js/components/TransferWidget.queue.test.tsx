// @vitest-environment jsdom
import { act, cleanup, render, screen } from '@testing-library/react';
import { afterEach, describe, expect, it } from 'vite-plus/test';
import { createUploadQueue, MAX_CONCURRENT_UPLOADS } from '@/lib/browser/uploadQueue';
import TransferProvider from '@/components/TransferProvider';
import TransferWidget from '@/components/TransferWidget';
import { flush, gatedTransport } from './uploadTestTransport';

afterEach(cleanup);

function setup() {
    const gate = gatedTransport();
    const queue = createUploadQueue({ transport: gate.transport, beforeUnloadTarget: null });
    render(
        <TransferProvider queue={queue}>
            <TransferWidget />
        </TransferProvider>,
    );
    const add = async (n: number) => {
        await act(async () => {
            for (let i = 0; i < n; i += 1)
                queue.enqueue({ fileName: `f${i}.txt`, size: 10, folderId: 1, folderName: 'Docs' });
            await flush();
        });
    };
    return { gate, queue, add };
}

const statuses = () => screen.getAllByTestId('transfer-status').map((el) => el.textContent);

describe('TransferWidget concurrency (Requirements 11.14, 11.15)', () => {
    it('uploads at most 3 files at once and keeps the rest queued', async () => {
        const { gate, add } = setup();
        await add(5);
        expect(MAX_CONCURRENT_UPLOADS).toBe(3);
        expect(statuses()).toEqual(['Uploading', 'Uploading', 'Uploading', 'Queued', 'Queued']);
        expect(gate.pendingCount()).toBe(3);
        expect(screen.getByText('5 uploading')).toBeTruthy();
    });

    it('starts the next queued transfer when one finishes', async () => {
        const { gate, add } = setup();
        await add(5);
        await act(async () => {
            gate.release();
            await flush();
        });
        expect(statuses()).toEqual(['Completed', 'Uploading', 'Uploading', 'Uploading', 'Queued']);
    });

    it('shows file name, target folder, progress and a cancel button per transfer', async () => {
        const { add } = setup();
        await add(1);
        expect(screen.getByText('f0.txt')).toBeTruthy();
        expect(screen.getByText('Docs')).toBeTruthy();
        expect(screen.getByRole('progressbar').getAttribute('aria-valuenow')).toBe('0');
        expect(screen.getByRole('button', { name: 'Cancel' })).toBeTruthy();
    });

    it('cancelling a queued transfer marks it cancelled and frees nothing for uploading ones', async () => {
        const { gate, add } = setup();
        await add(4);
        await act(async () => {
            screen.getAllByRole('button', { name: 'Cancel' })[3].click();
            await flush();
        });
        expect(statuses()).toEqual(['Uploading', 'Uploading', 'Uploading', 'Cancelled']);
        expect(gate.pendingCount()).toBe(3);
    });
});
