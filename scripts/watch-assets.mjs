import { spawn } from 'node:child_process';
import { watch } from 'chokidar';

// Rebuild the frontend when sources change. The output lives under public/assets, so the
// watcher must ignore it: watching the build output would rebuild on its own writes.
const watcher = watch(['resources/scripts', 'packages/sdk/panel.css'], {
    ignore: ['public/assets/**', '**/node_modules/**', '**/*.spec.*', '**/*.stories.*', '**/*.test.*'],
    persistent: true,
});

let timer;
let building = false;
let pending = false;

const build = () => {
    if (building) {
        pending = true;

        return;
    }

    building = true;

    const child = spawn('npx', ['vite', 'build'], { stdio: 'inherit' });

    child.on('error', (error) => {
        building = false;
        console.error(`[watch] build failed: ${error.message}`);
        if (pending) {
            pending = false;
            build();
        }
    });

    child.on('close', (code) => {
        building = false;

        if (code !== 0) {
            console.error(`[watch] build exited with ${code}`);
        }

        if (pending) {
            pending = false;
            build();
        }
    });
};

watcher.on('all', (_event, path) => {
    if (!path) {
        return;
    }

    clearTimeout(timer);
    timer = setTimeout(build, 250);
});

build();
