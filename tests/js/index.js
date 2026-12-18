// `node --test tests/js/` hands the runner a directory, which Node 22 loads
// as a module (this file) rather than searching it for tests; load them here.
import("./weird.test.mjs");
