// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vite-plus/test';
import { createUploadQueue } from '@/lib/browser/uploadQueue';
import UploadConflictDialog from '@/components/UploadConflictDialog';
import UploadMenu from '@/components/UploadMenu';
import { useUploadFlow } from '@/components/useUploadFlow';
import { flush, gatedTransport } from './uploadTestTransport';

afterEach(cleanup);

describe('UploadConflictDialog (Requirements 11.17 to 11.20)', () => {
    it.each([
        ['Replace', 'replace'],
        ['Keep both', 'keep_both'],
        ['Skip', 'skip'],
    ])('%s reports the %s decision', (label, action) => {
        const onDecide = vi.fn();
        render(<UploadConflictDialog fileName="a.txt" remaining={0} onDecide={onDecide} />);
        fireEvent.click(screen.getByRole('button', { name: label }));
        expect(onDecide).toHaveBeenCalledWith({ action, applyToAll: false });
    });

    it('offers apply-to-all only when more conflicts remain', () => {
        const { rerender } = render(<UploadConflictDialog fileName="a.txt" remaining={0} onDecide={() => undefined} />);
        expect(screen.queryByRole('checkbox')).toBeNull();
        rerender(<UploadConflictDialog fileName="a.txt" remaining={2} onDecide={() => undefined} />);
        expect(screen.getByText(/Apply to all \(2 more\)/)).toBeTruthy();
    });

    it('passes applyToAll when the box is checked', () => {
        const onDecide = vi.fn();
        render(<UploadConflictDialog fileName="a.txt" remaining={2} onDecide={onDecide} />);
        fireEvent.click(screen.getByRole('checkbox'));
        fireEvent.click(screen.getByRole('button', { name: 'Skip' }));
        expect(onDecide).toHaveBeenCalledWith({ action: 'skip', applyToAll: true });
    });
});

function Harness({ queue, existingNames }: { queue: ReturnType<typeof createUploadQueue>; existingNames: string[] }) {
    const flow = useUploadFlow({ folderId: 1, folderName: 'Docs', existingNames, queue });
    return (
        <>
            <UploadMenu onFiles={(c) => void flow.start(c)} />
            {flow.dialogs}
        </>
    );
}

async function pick(files: File[]) {
    await act(async () => {
        fireEvent.change(screen.getByTestId('upload-files-input'), { target: { files } });
        await flush();
    });
}

function setup(existingNames: string[]) {
    const queue = createUploadQueue({ transport: gatedTransport().transport, beforeUnloadTarget: null });
    render(<Harness queue={queue} existingNames={existingNames} />);
    return queue;
}

const file = (name: string) => new File(['x'], name, { type: 'text/plain' });
const click = async (name: string) => {
    await act(async () => {
        fireEvent.click(screen.getByRole('button', { name }));
        await flush();
    });
};

describe('conflict decisions in the upload flow', () => {
    it('replace enqueues the upload as a replacement under the same name', async () => {
        const queue = setup(['a.txt']);
        await pick([file('a.txt')]);
        expect(queue.getTransfers()).toHaveLength(0);
        await click('Replace');
        const [t] = queue.getTransfers();
        expect(t.request.fileName).toBe('a.txt');
        expect(t.request.replace).toBe(true);
    });

    it('keep both enqueues under a new unique name', async () => {
        const queue = setup(['a.txt', 'a (1).txt']);
        await pick([file('a.txt')]);
        await click('Keep both');
        const [t] = queue.getTransfers();
        expect(t.request.fileName).toBe('a (2).txt');
        expect(t.request.replace).toBe(false);
    });

    it('skip enqueues nothing for that file but still uploads the others', async () => {
        const queue = setup(['a.txt']);
        await pick([file('a.txt'), file('b.txt')]);
        await click('Skip');
        expect(queue.getTransfers().map((t) => t.request.fileName)).toEqual(['b.txt']);
    });

    it('asks once per conflict, then applies one choice to all when ticked', async () => {
        const queue = setup(['a.txt', 'b.txt', 'c.txt']);
        await pick([file('a.txt'), file('b.txt'), file('c.txt')]);
        expect(screen.getByRole('dialog').textContent).toContain('a.txt');
        await click('Skip');
        expect(screen.getByRole('dialog').textContent).toContain('b.txt');
        fireEvent.click(screen.getByRole('checkbox'));
        await click('Replace');
        expect(screen.queryByRole('dialog')).toBeNull();
        expect(queue.getTransfers().map((t) => [t.request.fileName, t.request.replace])).toEqual([
            ['b.txt', true],
            ['c.txt', true],
        ]);
    });
});
