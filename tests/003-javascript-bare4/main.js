function foo() {
	try {
		bar();
	} catch (e) {
		throw e;
	}
}

function bar() {
	throw new Error("This function always errors.");
}