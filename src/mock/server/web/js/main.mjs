// What `index.html` loads. Everything else is a module that only defines
// things, so that each of them can be loaded and tested without a page.

import { start } from './app.mjs';

start();
