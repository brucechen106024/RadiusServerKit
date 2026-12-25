// An asynchronous test fails until it has finished: a promise that never settles
// would otherwise empty the event loop and exit 0.
function finish(test) {
    process.exitCode = 1;
    test().then(() => { process.exitCode = 0; }, error => { console.error(error); });
}
module.exports = {finish};
