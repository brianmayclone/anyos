'use strict';
// V8 takes an exception outside of the functions of a module for a caught one,
// because Node.js waits for the module. This is the last moment to look at it.
process.on('uncaughtExceptionMonitor', (error) => {
  debugger;
});
