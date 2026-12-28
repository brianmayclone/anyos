// Named channels are shared by all modules in one Node runtime.
(function () {
    const channels = new Map();
    function channel(name) {
        if (channels.has(name)) return channels.get(name);
        const subscribers = [];
        const ch = {
            name,
            get hasSubscribers() { return subscribers.length > 0; },
            subscribe(fn) { subscribers.push(fn); },
            unsubscribe(fn) {
                const index = subscribers.indexOf(fn);
                if (index < 0) return false;
                subscribers.splice(index, 1);
                return true;
            },
            publish(message) {
                for (const fn of subscribers.slice()) fn(message, name);
            }
        };
        channels.set(name, ch);
        return ch;
    }
    return {
        channel,
        hasSubscribers(name) { return channels.has(name) && channel(name).hasSubscribers; },
        subscribe(name, fn) { channel(name).subscribe(fn); },
        unsubscribe(name, fn) { return channels.has(name) && channel(name).unsubscribe(fn); }
    };
})()
