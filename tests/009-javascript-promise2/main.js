function doError() {
	throw new Error("Doing an error.");
}

function main() {
	new Promise(() => {
		try {
			doError();
		} catch (e) {
			console.log("An error was done, and caught.");
		}
	}).then(() => {});
	
	new Promise(() => {
		doError();
	}).then(
		() => {}
	);
}