# langout

Approaches like comprenhensible input are useful for language learning but probably
incredibly overrated ([languagejones video on this](https://www.youtube.com/watch?v=qE45KoflS3k)).
Instead getting students to generate output and also generate it quickly instead of
slower generation like in an exam seems like a good approach. This project attempts to do that
with LLMs mainly targetted on my Japanese learning (but I may make it general to other languages).

## the approach 

For a general approach my thought is that you run through roleplay scenarios with
some amount of pre-determined knowledge given to you in either your own native language or your
target language. Things like:

Scenario: You are ordering food at a restaurant you'll be given some options by the server.
However, you have a gluten allergy. Enquire about this and select a dish to order.

There's then the option for text output from the speaking partner or audio output (if there's a
TTS connected). You have a timeout configurable for each turn of the conversation to start speaking.
You have to hit all the conversation points asked of you and then at the end you'll get a grammar
review and grade. Also for things like pronunciation quality.
