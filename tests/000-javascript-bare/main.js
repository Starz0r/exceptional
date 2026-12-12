function foo() {
	bar();
}

function bar() {
	throw new Error("This function always errors and must be caught!");
}