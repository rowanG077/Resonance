// Show the three examples in the chapter, including the complete document
// supplied by gel-label. The command lets readers check the result in-game.
const gelLayers = document.getElementById("gel-layers");
if (gelLayers) {
    const patches = gelLayers.querySelector("#gel-patches");
    const replacement = gelLayers.querySelector("#gel-replacement");
    function showOrder() {
        const order = ["gel-price", "gel-fee"];
        if (patches.value === "fee") order.reverse();
        if (replacement.value) order.splice(Number(replacement.value), 0, "gel-label");

        const rows = gelLayers.querySelector("tbody");
        rows.replaceChildren();
        let name = "Apple Gel";
        let price = 50;
        for (const layer of ["Base", ...order]) {
            if (layer === "gel-label") {
                name = "Orchard Gel";
                price = 50;
            } else if (layer === "gel-price") {
                price = 200;
            } else if (layer === "gel-fee") {
                price += 10;
            }
            const row = rows.insertRow();
            for (const value of [layer, name, price]) row.insertCell().textContent = value;
        }
        gelLayers.querySelector("output").textContent =
            `${name} costs ${2 * price} Gald to buy without a discount.`;
        const flags = order.map(layer => `--mod workshop/${layer}`).join(" ");
        gelLayers.querySelector("code").textContent =
            `./resonance --no-default-mods ${flags} --check-mods items/apple-gel/item.jsonc`;
    }

    gelLayers.addEventListener("change", showOrder);
    showOrder();
    gelLayers.hidden = false;
}
