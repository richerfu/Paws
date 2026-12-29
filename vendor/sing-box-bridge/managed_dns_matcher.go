package main

import (
	"errors"
	"strings"
)

func pawsDNSMatcherExpression(matcher string) (string, error) {
	matcher = strings.TrimSpace(matcher)
	if matcher == "" {
		return "", errors.New("empty DNS policy matcher")
	}
	if matcher == "*" || matcher == "+" {
		return "DOMAIN-REGEX,.+", nil
	}
	if strings.HasPrefix(matcher, "+.") {
		rest := strings.TrimPrefix(matcher, "+.")
		if rest != "" && !strings.ContainsAny(rest, "*+?") {
			return "DOMAIN-SUFFIX," + rest, nil
		}
	} else if strings.HasPrefix(matcher, "*.") {
		rest := strings.TrimPrefix(matcher, "*.")
		if rest != "" && !strings.ContainsAny(rest, "*+?") {
			return "DOMAIN-REGEX,^[^.]+(?:\\.[^.]+)*\\." + escapePawsDomain(rest) + "$", nil
		}
	}
	if strings.ContainsAny(matcher, "*+?") {
		if strings.ContainsRune(matcher, '?') {
			return "", errors.New("DNS policy wildcard is not representable")
		}
		labels := strings.Split(matcher, ".")
		if len(labels) == 0 {
			return "", errors.New("DNS policy wildcard is not representable")
		}
		var pattern strings.Builder
		pattern.WriteByte('^')
		if labels[0] == "+" {
			if len(labels) < 2 {
				return "", errors.New("DNS policy wildcard is not representable")
			}
			pattern.WriteString("(?:[^.]+\\.)*")
			labels = labels[1:]
		}
		for i, label := range labels {
			if label == "" {
				return "", errors.New("DNS policy wildcard is not representable")
			}
			if i > 0 {
				pattern.WriteString("\\.")
			}
			if label == "*" {
				pattern.WriteString("[^.]+")
			} else if strings.ContainsAny(label, "*+?") {
				return "", errors.New("DNS policy wildcard is not representable")
			} else {
				pattern.WriteString(escapePawsDomain(label))
			}
		}
		pattern.WriteByte('$')
		return "DOMAIN-REGEX," + pattern.String(), nil
	}
	return "DOMAIN," + matcher, nil
}

func escapePawsDomain(value string) string {
	var result strings.Builder
	for _, char := range value {
		if strings.ContainsRune(`\.^$|()[]{}*+?`, char) {
			result.WriteByte('\\')
		}
		result.WriteRune(char)
	}
	return result.String()
}
