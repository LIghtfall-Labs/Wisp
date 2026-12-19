const btn = t => [...document.querySelectorAll("button")].find(b => b.textContent === t);
btn("add").click();
btn("add").click();
btn("run").click();
btn("hide ticker").click();
console.log("count: " + document.querySelector("[class^=count_]").textContent);
console.log("seen: " + document.querySelector("[class^=seen_]").textContent);
