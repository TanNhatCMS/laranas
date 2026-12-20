// @vitest-environment jsdom
// Task 21.6: grid tiles show a thumbnail for images and a file-type icon otherwise.
import { cleanup, fireEvent, render, screen, within } from '@testing-library/react';
import { afterEach, describe, expect, it } from 'vite-plus/test';
import MainList from '@/components/MainList';
import { makeFile, makeFolder } from './shellTestFixtures';

afterEach(cleanup);

const image = makeFile(1, 'photo.png', 10, { type: 'image' });
const doc = makeFile(2, 'notes.txt', 10, { type: 'document' });
const video = makeFile(3, 'clip.mp4', 10, { type: 'video' });
const noThumbImage = makeFile(4, 'raw.png', 10, { type: 'image' });

const thumbnailUrl = (f: { id: number }) => (f.id === 1 ? '/thumb/1' : null);

describe('MainList grid thumbnails and icons (Requirements 10.4, 10.8)', () => {
    it('shows the thumbnail for an image tile', () => {
        render(<MainList items={[image]} view="grid" thumbnailUrl={thumbnailUrl} />);
        const img = within(screen.getByTestId('tile-file-1')).getByRole('img') as HTMLImageElement;
        expect(img.getAttribute('src')).toBe('/thumb/1');
    });

    it('shows a file-type icon for files without a thumbnail', () => {
        render(<MainList items={[doc, video, noThumbImage]} view="grid" thumbnailUrl={thumbnailUrl} />);
        for (const [id, icon] of [
            [2, 'document'],
            [3, 'video'],
            [4, 'image'],
        ] as const) {
            const tile = screen.getByTestId(`tile-file-${id}`);
            expect(within(tile).queryByRole('img')).toBeNull();
            expect(tile.querySelector(`[data-file-icon="${icon}"]`)).not.toBeNull();
        }
    });

    it('falls back to the icon when the thumbnail fails to load', () => {
        render(<MainList items={[image]} view="grid" thumbnailUrl={thumbnailUrl} />);
        const tile = screen.getByTestId('tile-file-1');
        fireEvent.error(within(tile).getByRole('img'));
        expect(within(tile).queryByRole('img')).toBeNull();
        expect(tile.querySelector('[data-file-icon="image"]')).not.toBeNull();
    });

    it('puts folders and files in separate blocks', () => {
        render(<MainList items={[doc, makeFolder(9, 'Kho')]} view="grid" />);
        expect(within(screen.getByRole('list', { name: 'Thư mục' })).getByTestId('tile-folder-9')).toBeTruthy();
        expect(within(screen.getByRole('list', { name: 'Tệp' })).getByTestId('tile-file-2')).toBeTruthy();
    });
});
