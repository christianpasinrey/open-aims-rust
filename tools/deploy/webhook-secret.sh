#!/usr/bin/env bash
# Prints the secret GitHub asks for when the webhook is created. Do not share it.
python3 -c 'import json; print(json.load(open("/opt/aims/hooks.json"))[0]["trigger-rule"]["and"][0]["match"]["secret"])'
