// Node-RED with adminAuth for the tests (user admin / connector-dev).
module.exports = {
    flowFile: "flows.json",
    uiPort: 1880,
    adminAuth: {
        type: "credentials",
        users: [{ username: "admin", password: "$2b$08$oenMKxa7d9dP2Qrax4jhVeSWxBYMuznVmA25f69z9jKf0kJHS.dCK", permissions: "*" }],
    },
    logging: { console: { level: "info" } },
};
